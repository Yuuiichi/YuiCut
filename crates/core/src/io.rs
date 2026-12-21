use crate::model::Project;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProjectIoError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn save_project(project: &Project, path: &Path) -> Result<(), ProjectIoError> {
    let json = serde_json::to_string_pretty(project)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn load_project(path: &Path) -> Result<Project, ProjectIoError> {
    let text = fs::read_to_string(path)?;
    let project: Project = serde_json::from_str(&text)?;
    Ok(project)
}
