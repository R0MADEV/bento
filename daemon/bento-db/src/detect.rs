//! Which database servers there are, in Docker and on this machine, and how to
//! get into them. The panel worked this out in TypeScript from the same list
//! of containers every other client reads.

use bento_docker::Container;
use serde::{Deserialize, Serialize};

use crate::is_open;

const LOCALHOST: &str = "127.0.0.1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mysql,
    Mariadb,
    Mongodb,
    Postgres,
    Redis,
}

/// MySQL before MariaDB: by the port alone they cannot be told apart.
const KINDS: [Kind; 5] = [Kind::Mysql, Kind::Mariadb, Kind::Mongodb, Kind::Postgres, Kind::Redis];

impl Kind {
    fn default_port(self) -> u16 {
        match self {
            Kind::Mysql | Kind::Mariadb => 3306,
            Kind::Mongodb => 27017,
            Kind::Postgres => 5432,
            Kind::Redis => 6379,
        }
    }

    fn of_port(port: u16) -> Option<Kind> {
        KINDS.into_iter().find(|kind| kind.default_port() == port)
    }

    /// By the image's name. MariaDB first: some of its images name both.
    fn of_image(image: &str) -> Option<Kind> {
        let image = image.to_lowercase();
        let names = [("mariadb", Kind::Mariadb), ("mysql", Kind::Mysql), ("mongo", Kind::Mongodb), ("postgres", Kind::Postgres), ("redis", Kind::Redis)];
        for (name, kind) in names {
            if image.contains(name) {
                return Some(kind);
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Docker,
    Local,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Server {
    pub kind: Kind,
    pub source: Source,
    pub host: String,
    pub port: u16,
    /// Its container; empty for one running on this machine.
    pub container: String,
}

/// What a server is entered with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub user: String,
    pub password: String,
    /// PostgreSQL's: the database to connect to when listing the others.
    pub connect_db: Option<String>,
}

/// The servers there are now: the running containers', then this machine's.
pub fn servers() -> Vec<Server> {
    servers_among(&bento_docker::list(), is_open)
}

/// How to enter a server: by its container's environment, or as each engine is
/// installed by default when it has none.
pub fn access(kind: Kind, container: &str) -> Access {
    let env = if container.is_empty() { Vec::new() } else { crate::db_inspect_env(container.to_string()) };
    access_from(kind, &env)
}

fn servers_among(containers: &[Container], is_open: impl Fn(u16) -> bool) -> Vec<Server> {
    let mut servers = Vec::new();
    // Who answers on a port Docker publishes is the container, not this machine.
    let mut taken = Vec::new();
    for container in containers {
        if !container.is_running() {
            continue;
        }
        let ports = ports_of(&container.ports);
        let Some(kind) = kind_of(&container.image, &ports) else { continue };
        let published = published_port(&ports, kind.default_port());
        taken.extend(published);
        servers.push(Server {
            kind,
            source: Source::Docker,
            host: LOCALHOST.into(),
            port: published.unwrap_or(kind.default_port()),
            container: container.name.clone(),
        });
    }
    for kind in KINDS {
        let port = kind.default_port();
        let is_this_machines = Kind::of_port(port) == Some(kind) && !taken.contains(&port) && is_open(port);
        if !is_this_machines {
            continue;
        }
        servers.push(Server { kind, source: Source::Local, host: LOCALHOST.into(), port, container: String::new() });
    }
    servers
}

/// A port a container listens on, and the one of this machine that leads to it.
struct Port {
    inside: u16,
    published: Option<u16>,
}

/// Docker's `0.0.0.0:3307->3306/tcp, 33060/tcp`.
fn ports_of(listed: &str) -> Vec<Port> {
    let mut ports = Vec::new();
    for entry in listed.split(',') {
        let entry = entry.split('/').next().unwrap_or_default().trim();
        let (outside, inside) = match entry.split_once("->") {
            Some((outside, inside)) => (outside.rsplit(':').next(), inside),
            None => (None, entry),
        };
        let Ok(inside) = inside.parse() else { continue };
        ports.push(Port { inside, published: outside.and_then(|port| port.parse().ok()) });
    }
    ports
}

fn published_port(ports: &[Port], inside: u16) -> Option<u16> {
    for port in ports {
        if port.inside == inside && port.published.is_some() {
            return port.published;
        }
    }
    None
}

/// The image's name is trusted only when the engine's port is there, or no
/// port is: a tool such as redis/redisinsight carries the name and listens
/// elsewhere. Otherwise the port says, which is how a custom image is known.
fn kind_of(image: &str, ports: &[Port]) -> Option<Kind> {
    let listens_on = |kind: Kind| ports.iter().any(|port| port.inside == kind.default_port());
    let by_image = Kind::of_image(image);
    if let Some(kind) = by_image.filter(|kind| ports.is_empty() || listens_on(*kind)) {
        return Some(kind);
    }
    for port in ports {
        if let Some(kind) = Kind::of_port(port.inside) {
            return Some(kind);
        }
    }
    None
}

fn access_from(kind: Kind, env: &[String]) -> Access {
    let or_empty = |name: &str| value_of(env, name).unwrap_or_default();
    match kind {
        Kind::Mysql | Kind::Mariadb => mysql_access(env),
        Kind::Mongodb => Access { user: or_empty("MONGO_INITDB_ROOT_USERNAME"), password: or_empty("MONGO_INITDB_ROOT_PASSWORD"), connect_db: None },
        Kind::Redis => Access { password: or_empty("REDIS_PASSWORD"), ..Access::default() },
        Kind::Postgres => Access {
            user: value_of(env, "POSTGRES_USER").unwrap_or_else(|| "postgres".into()),
            password: or_empty("POSTGRES_PASSWORD"),
            connect_db: Some(value_of(env, "POSTGRES_DB").unwrap_or_else(|| "postgres".into())),
        },
    }
}

/// Root sees every database, so it goes first; then the app's own user, then
/// root without a password. MariaDB's images take either prefix.
fn mysql_access(env: &[String]) -> Access {
    let named = |name: &str| value_of(env, &format!("MARIADB_{name}")).or_else(|| value_of(env, &format!("MYSQL_{name}")));
    let as_user = |user: String, password: String| Access { user, password, connect_db: None };
    if let Some(password) = named("ROOT_PASSWORD") {
        return as_user("root".into(), password);
    }
    match (named("USER"), named("PASSWORD")) {
        (Some(user), Some(password)) if !user.is_empty() => as_user(user, password),
        _ => as_user("root".into(), String::new()),
    }
}

fn value_of(env: &[String], name: &str) -> Option<String> {
    for entry in env {
        let Some((key, value)) = entry.split_once('=') else { continue };
        if key == name {
            return Some(value.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(name: &str, image: &str, ports: &str) -> Container {
        Container { name: name.into(), image: image.into(), ports: ports.into(), state: "running".into(), ..Container::default() }
    }

    fn found(image: &str, ports: &str) -> Option<(Kind, u16)> {
        let servers = servers_among(&[container("c", image, ports)], |_| false);
        servers.first().map(|server| (server.kind, server.port))
    }

    #[test]
    fn a_container_is_a_server_by_its_image_and_the_port_it_publishes() {
        assert_eq!(
            servers_among(&[container("pg1", "postgres:16", "0.0.0.0:55432->5432/tcp, :::55432->5432/tcp")], |_| false),
            [Server { kind: Kind::Postgres, source: Source::Docker, host: "127.0.0.1".into(), port: 55432, container: "pg1".into() }]
        );
        assert_eq!(found("docker.io/bitnami/MySQL:8", "3306/tcp"), Some((Kind::Mysql, 3306)));
        assert_eq!(found("mariadb:11", ""), Some((Kind::Mariadb, 3306)), "no port to tell: its image is trusted");
        assert_eq!(found("mongo:7", "0.0.0.0:1->1/tcp, 27017/tcp"), Some((Kind::Mongodb, 27017)));
    }

    #[test]
    fn a_custom_image_is_known_by_its_port() {
        assert_eq!(found("aps-db", "0.0.0.0:3307->3306/tcp, 33060/tcp"), Some((Kind::Mysql, 3307)));
        assert_eq!(found("pgvector/pgvector:pg17", "5432/tcp"), Some((Kind::Postgres, 5432)));
    }

    #[test]
    fn what_only_carries_the_name_or_is_stopped_is_none() {
        assert_eq!(found("redis/redisinsight:latest", "0.0.0.0:5540->5540/tcp"), None);
        assert_eq!(found("nginx:latest", "0.0.0.0:5432->80/tcp"), None, "the host's port says nothing");
        let stopped = Container { state: "exited".into(), ..container("old", "postgres:16", "") };
        assert!(servers_among(&[stopped], |_| false).is_empty());
    }

    #[test]
    fn this_machine_s_are_the_default_ports_no_container_has_taken() {
        let local = servers_among(&[], |port| port == 5432 || port == 3306);
        let seen: Vec<_> = local.iter().map(|server| (server.kind, server.source, server.container.as_str())).collect();
        assert_eq!(seen, [(Kind::Mysql, Source::Local, ""), (Kind::Postgres, Source::Local, "")], "each port once");

        let published = container("pg1", "postgres:16", "0.0.0.0:5432->5432/tcp");
        assert_eq!(servers_among(&[published], |port| port == 5432).len(), 1, "that port is the container's");
    }

    /// A container that does not publish its port is not who answers on it.
    #[test]
    fn a_container_with_no_published_port_does_not_hide_this_machine_s() {
        let inside = container("r1", "redis:7", "6379/tcp");
        let servers = servers_among(&[inside], |port| port == 6379);
        assert_eq!(servers.iter().map(|server| server.source).collect::<Vec<_>>(), [Source::Docker, Source::Local]);
    }

    fn entered(kind: Kind, env: &[&str]) -> (String, String) {
        let env: Vec<String> = env.iter().map(|entry| entry.to_string()).collect();
        let access = access_from(kind, &env);
        (access.user, access.password)
    }

    fn pair(user: &str, password: &str) -> (String, String) {
        (user.into(), password.into())
    }

    #[test]
    fn mysql_is_entered_as_root_else_as_the_app_s_user() {
        let app = ["MYSQL_USER=app", "MYSQL_PASSWORD=p=ss"];
        assert_eq!(entered(Kind::Mysql, &["MYSQL_ROOT_PASSWORD=secret", app[0], app[1]]), pair("root", "secret"), "root sees every database");
        assert_eq!(entered(Kind::Mysql, &app), pair("app", "p=ss"));
        assert_eq!(entered(Kind::Mysql, &["MYSQL_USER=app"]), pair("root", ""), "a user without a password is no use");
        assert_eq!(entered(Kind::Mariadb, &["MARIADB_ROOT_PASSWORD=m"]), pair("root", "m"), "its images name their own");
        assert_eq!(entered(Kind::Mariadb, &["MARIADB_USER=app", "MARIADB_PASSWORD=m"]), pair("app", "m"));
    }

    #[test]
    fn each_engine_has_its_own_and_its_default() {
        let env = vec!["POSTGRES_USER=nixon".to_string(), "POSTGRES_PASSWORD=pw".into(), "POSTGRES_DB=db".into()];
        assert_eq!(access_from(Kind::Postgres, &env), Access { user: "nixon".into(), password: "pw".into(), connect_db: Some("db".into()) });
        assert_eq!(access_from(Kind::Postgres, &[]), Access { user: "postgres".into(), password: String::new(), connect_db: Some("postgres".into()) });
        assert_eq!(entered(Kind::Mongodb, &["MONGO_INITDB_ROOT_USERNAME=admin", "MONGO_INITDB_ROOT_PASSWORD=pw"]), pair("admin", "pw"));
        assert_eq!(entered(Kind::Mongodb, &[]), pair("", ""));
        assert_eq!(entered(Kind::Redis, &["REDIS_PASSWORD_FILE=/x", "REDIS_PASSWORD=secret"]), pair("", "secret"));
        assert_eq!(entered(Kind::Mysql, &[]), pair("root", ""));
    }
}
