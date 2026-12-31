use crate::*;
use crate::devcontainer::isolate::BENTO_OVERRIDE;


pub fn get_docker_used_subnets() -> Vec<String> {
    let bin = match docker_bin() {
        Some(b) => b,
        None => return vec![],
    };
    let ids = match Command::new(&bin).args(["network", "ls", "-q"]).output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => return vec![],
    };
    let mut args = vec!["network".to_string(), "inspect".into(), "--format".into(), "{{range .IPAM.Config}}{{.Subnet}}|{{end}}".into()];
    for id in ids.lines() {
        let id = id.trim();
        if !id.is_empty() {
            args.push(id.to_string());
        }
    }
    if args.len() == 4 {
        return vec![];
    }
    // Every network in one inspect: one per network, one after another, made
    // creating a task wait for each of them.
    match Command::new(&bin).args(&args).output() {
        Ok(out) => subnets_in(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => vec![],
    }
}

/// The subnets in `docker network inspect`'s output: one line per network,
/// each subnet followed by `|`.
pub fn subnets_in(output: &str) -> Vec<String> {
    let mut subnets = Vec::new();
    for part in output.split(['|', '\n']) {
        let subnet = part.trim();
        if !subnet.is_empty() {
            subnets.push(subnet.to_string());
        }
    }
    subnets
}

// The subnets the stacks in sibling folders declare (worktrees beside it,
// usually): stopped, Docker does not hold them, but each is that stack's.
pub fn get_sibling_override_subnets(worktree_path: &str) -> Vec<String> {
    let this = std::path::Path::new(worktree_path);
    let Some(parent) = this.parent() else { return vec![] };
    let Ok(entries) = std::fs::read_dir(parent) else { return vec![] };
    let mut subnets = vec![];
    for entry in entries.flatten() {
        if entry.path() == this {
            continue;
        }
        let mut files = vec![format!(".devcontainer/{BENTO_OVERRIDE}"), BENTO_OVERRIDE.to_string()];
        for name in crate::environment::COMPOSE_NAMES {
            files.push(crate::environment::override_of(name));
        }
        for file in files {
            let Ok(content) = std::fs::read_to_string(entry.path().join(file)) else { continue };
            subnets.extend(declared_subnets(&content));
        }
    }
    subnets
}

/// Every subnet a worktree's may not take: Docker's networks, the stacks
/// of the folders beside it (stopped, Docker does not hold them) and the
/// ledger's (`claimed`: other projects' worktrees and mains).
pub fn used_subnets(worktree_path: &str, claimed: &[String]) -> Vec<crate::cidr::Cidr> {
    let mut texts = get_docker_used_subnets();
    texts.extend(get_sibling_override_subnets(worktree_path));
    texts.extend(claimed.iter().cloned());
    let mut used = Vec::new();
    for text in texts {
        let Some(cidr) = crate::cidr::Cidr::parse(&text) else { continue };
        used.push(cidr);
    }
    used
}

/// The subnets a compose file declares (`- subnet: 10.189.22.0/24`).
pub fn declared_subnets(content: &str) -> Vec<String> {
    let mut subnets = Vec::new();
    for line in content.lines() {
        let item = line.trim().trim_start_matches('-').trim();
        let Some(subnet) = item.strip_prefix("subnet:") else { continue };
        subnets.push(subnet.trim().trim_matches('"').to_string());
    }
    subnets
}

#[cfg(test)]
mod subnets_in_tests {
    use super::*;

    #[test]
    fn every_network_s_subnets_are_read_from_one_inspect() {
        let output = "172.18.0.0/16|\n10.10.0.0/24|fd00::/64|\n\n|\n";
        assert_eq!(subnets_in(output), ["172.18.0.0/16", "10.10.0.0/24", "fd00::/64"]);
    }

    #[test]
    fn the_subnet_of_an_override_is_read_from_its_list_item() {
        let content = "networks:\n  net:\n    ipam:\n      config:\n        - subnet: 10.189.22.0/24\n";
        assert_eq!(declared_subnets(content), vec!["10.189.22.0/24".to_string()]);
    }


}
