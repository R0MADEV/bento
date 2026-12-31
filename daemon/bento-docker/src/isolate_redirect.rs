//! A worktree's stack runs on its own subnet, but a project may have the main
//! stack's addresses written in its code (`vite.config.ts` proxying to
//! `10.189.3.23`). Without touching the project, each service of the worktree
//! gets a tiny helper living in its network namespace that rewrites every main
//! address to the worktree's own (`iptables` DNAT in that namespace only), so
//! the code reaches its own branch's backend and database.

use crate::tools_image::TOOLS_IMAGE;

/// The helper services for `moves` — each service's `(name, main_ip, worktree_ip)`.
pub fn redirect_helpers_block(moves: &[(String, String, String)], worktree: &str) -> String {
    if moves.is_empty() {
        return String::new();
    }
    let script = redirect_script(moves);
    let mut yaml = String::new();
    for (service, _, _) in moves {
        // Bento builds the image itself before compose runs (`tools_image`):
        // compose never reaches a registry for it.
        yaml.push_str(&format!(
            "  bento-redirect-{service}:\n    container_name: {worktree}-bento-redirect-{service}\n    image: {TOOLS_IMAGE}\n    pull_policy: never\n"
        ));
        yaml.push_str(&format!(
            "    network_mode: \"service:{service}\"\n    cap_add:\n      - NET_ADMIN\n    restart: unless-stopped\n    command: [\"sh\", \"-c\", \"{script}\"]\n"
        ));
    }
    yaml
}

// Rewrites the main addresses in Bento's own chain, jumped to from OUTPUT:
// OUTPUT also holds Docker's rule for its embedded DNS (127.0.0.11), so it is
// never flushed. Idempotent: the chain is emptied and the jump added once.
// Then it stays up so the namespace keeps its rules.
fn redirect_script(moves: &[(String, String, String)]) -> String {
    let mut script = String::from("(iptables -t nat -N BENTO_REDIRECT 2>/dev/null; true) && iptables -t nat -F BENTO_REDIRECT");
    for (_, from, to) in moves {
        script.push_str(&format!(" && iptables -t nat -A BENTO_REDIRECT -d {from} -j DNAT --to-destination {to}"));
    }
    script.push_str(" && (iptables -t nat -C OUTPUT -j BENTO_REDIRECT || iptables -t nat -A OUTPUT -j BENTO_REDIRECT)");
    script.push_str(" && exec sleep infinity");
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves() -> Vec<(String, String, String)> {
        vec![
            ("db".into(), "10.189.3.22".into(), "10.189.5.22".into()),
            ("php-fpm".into(), "10.189.3.23".into(), "10.189.5.23".into()),
        ]
    }

    #[test]
    fn each_service_gets_a_helper_living_in_its_network() {
        let yaml = redirect_helpers_block(&moves(), "wt");
        assert!(yaml.contains("  bento-redirect-php-fpm:\n"));
        assert!(yaml.contains("    container_name: wt-bento-redirect-php-fpm\n"));
        assert!(yaml.contains("    network_mode: \"service:php-fpm\"\n"));
        assert!(yaml.contains("    cap_add:\n      - NET_ADMIN\n"));
    }

    #[test]
    fn the_helper_sends_every_main_address_to_the_worktree_one() {
        let yaml = redirect_helpers_block(&moves(), "wt");
        assert!(yaml.contains("-d 10.189.3.22 -j DNAT --to-destination 10.189.5.22"));
        assert!(yaml.contains("-d 10.189.3.23 -j DNAT --to-destination 10.189.5.23"));
    }

    #[test]
    fn every_helper_uses_bentos_own_image_and_never_reaches_a_registry() {
        let yaml = redirect_helpers_block(&moves(), "wt");
        assert_eq!(yaml.matches(&format!("    image: {TOOLS_IMAGE}\n")).count(), 2);
        assert_eq!(yaml.matches("    pull_policy: never\n").count(), 2);
        assert!(!yaml.contains("build:"), "Bento builds the image itself, before compose runs");
    }

    #[test]
    fn the_helper_keeps_dockers_own_rules_and_writes_only_its_chain() {
        let yaml = redirect_helpers_block(&moves(), "wt");
        assert!(!yaml.contains("-F OUTPUT"), "flushing OUTPUT drops Docker's DNS rule");
        assert!(yaml.contains("-N BENTO_REDIRECT"));
        assert!(yaml.contains("-F BENTO_REDIRECT"));
        assert!(yaml.contains("-A BENTO_REDIRECT -d 10.189.3.23 -j DNAT --to-destination 10.189.5.23"));
        assert!(yaml.contains("-C OUTPUT -j BENTO_REDIRECT || iptables -t nat -A OUTPUT -j BENTO_REDIRECT"));
    }

    #[test]
    fn a_stack_whose_addresses_did_not_move_gets_no_helpers() {
        assert_eq!(redirect_helpers_block(&[], "wt"), "");
    }

}
