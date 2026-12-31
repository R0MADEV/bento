use crate::*;


pub fn relative_path_string(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub fn valid_project_key(project_key: &str) -> bool {
    let key = Path::new(project_key);
    !project_key.is_empty()
        && key.components().count() == 1
        && matches!(key.components().next(), Some(Component::Normal(_)))
}
