//! What the core answers when an environment cannot be prepared or started:
//! codes every client words its own way.

/// The codes, as they travel (their text) and as TypeScript checks them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "kebab-case")]
pub enum DockerError {
    /// The worktree has no compose file.
    NoCompose,
    /// The worktree has no prepared devcontainer.
    NoDevcontainer,
    /// VS Code's Dev Containers extension is not on this machine.
    NoDevcontainerCli,
    /// The main checkout: its environment is main's, never planned by Bento.
    MainCheckout,
}

impl DockerError {
    /// Its text, as an error travels.
    pub fn as_str(self) -> &'static str {
        match self {
            DockerError::NoCompose => "no-compose",
            DockerError::NoDevcontainer => "no-devcontainer",
            DockerError::NoDevcontainerCli => "no-devcontainer-cli",
            DockerError::MainCheckout => "main-checkout",
        }
    }
}

impl From<DockerError> for String {
    fn from(error: DockerError) -> String {
        error.as_str().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_code_travels_as_its_serialized_name() {
        for error in [DockerError::NoCompose, DockerError::NoDevcontainer, DockerError::NoDevcontainerCli, DockerError::MainCheckout] {
            assert_eq!(serde_json::to_string(&error).unwrap(), format!("\"{}\"", error.as_str()));
        }
        assert_eq!(DockerError::NoCompose.as_str(), "no-compose");
    }
}
