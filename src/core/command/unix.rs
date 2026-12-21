use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};

pub fn find(dir: &Path) -> Option<PathBuf> {
    let file = dir.join("godot");
    let m = file.metadata().ok()?;
    (m.is_file() && m.permissions().mode() & 0o111 != 0).then_some(file)
}

pub fn executable(binary: PathBuf) -> PathBuf {
    binary
}

pub fn identity(source: &Path) -> Result<String> {
    Ok(source.to_str().context("Invalid gdvm path")?.into())
}
pub fn matches(target: &Path, identity: &str) -> bool {
    fs::read_link(target).is_ok_and(|p| p == Path::new(identity))
}
pub fn install(target: &Path, source: &Path) -> Result<()> {
    Ok(symlink(source, target)?)
}

const SH: &str = r#"
# gdvm: godot command
case ":$PATH:" in
    *":$HOME/.gdvm/bin:"*) ;;
    *) export PATH="$HOME/.gdvm/bin:$PATH" ;;
esac
# gdvm: end
"#;
const FISH: &str = r#"
# gdvm: godot command
if not contains -- "$HOME/.gdvm/bin" $PATH
    set -gx PATH "$HOME/.gdvm/bin" $PATH
end
# gdvm: end
"#;

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    file: PathBuf,
    created: bool,
    fish: bool,
}
pub type Changes = Vec<Profile>;

fn profiles(home: &Path, shell: &str) -> Result<Vec<PathBuf>> {
    let path = |name: &str| home.join(name);
    Ok(match shell {
        "fish" => vec![
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| path(".config"))
                .join("fish/conf.d/gdvm.fish"),
        ],
        "zsh" => vec![
            env::var_os("ZDOTDIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.to_owned())
                .join(".zshrc"),
        ],
        "bash" => {
            let login = [".bash_profile", ".bash_login", ".profile"]
                .map(path)
                .into_iter()
                .find(|p| p.exists())
                .unwrap_or_else(|| path(".profile"));
            vec![path(".bashrc"), login]
        }
        "sh" | "dash" | "ksh" => vec![path(".profile")],
        _ => anyhow::bail!(
            "Unsupported shell {shell}. Add ~/.gdvm/bin to PATH before enabling the command."
        ),
    })
}

// Replace only our exact block, preserving user edits and profile permissions.
fn edit(profile: &Profile, add: bool) -> Result<bool> {
    let path = &profile.file;
    // A profile replaced by a new symlink belongs to the user.
    if path.is_symlink() || (path.try_exists()? && !path.is_file()) {
        if !add {
            return Ok(false);
        }
        anyhow::bail!("Expected a regular shell profile");
    }
    let block = if profile.fish { FISH } else { SH };
    let mut text = if path.try_exists()? {
        fs::read_to_string(path)?
    } else {
        String::new()
    };
    if add {
        if text.contains(block) {
            return Ok(false);
        }
        text.push_str(block);
    } else if let Some(start) = text.find(block) {
        text.replace_range(start..start + block.len(), "");
        if text.is_empty() && profile.created {
            fs::remove_file(path)?;
            return Ok(true);
        }
    } else {
        return Ok(false);
    }
    let parent = path.parent().context("Invalid shell profile path")?;
    fs::create_dir_all(parent)?;
    let tmp = tempfile::NamedTempFile::new_in(parent)?;
    fs::write(tmp.path(), text)?;
    if path.exists() {
        fs::set_permissions(tmp.path(), path.metadata()?.permissions())?;
    }
    tmp.persist(path)?;
    Ok(true)
}

fn apply(profiles: &[Profile], add: bool) -> Result<Changes> {
    let mut changed = vec![];
    for profile in profiles {
        match edit(profile, add) {
            Ok(true) => changed.push(profile.clone()),
            Ok(false) => (),
            Err(e) => {
                for prior in changed.iter().rev() {
                    let _ = edit(prior, !add);
                }
                return Err(e.context(format!("Could not update {}", profile.file.display())));
            }
        }
    }
    Ok(changed)
}

pub fn add_path(bin: &Path) -> Result<Changes> {
    if env::split_paths(&env::var_os("PATH").unwrap_or_default()).any(|dir| dir == bin) {
        return Ok(vec![]);
    }
    let home = bin
        .parent()
        .and_then(Path::parent)
        .context("Missing home directory")?;
    let shell = env::var("SHELL").unwrap_or_else(|_| "bash".into());
    let shell = shell.rsplit('/').next().unwrap();
    let mut files = vec![];
    for path in profiles(home, shell)? {
        let created = !path.try_exists()?;
        let file = if created && !path.is_symlink() {
            path
        } else {
            path.canonicalize()?
        };
        ensure!(
            file.is_absolute(),
            "Expected an absolute shell profile path"
        );
        files.push(Profile {
            file,
            created,
            fish: shell == "fish",
        });
    }
    apply(&files, true)
}
pub fn remove_path(_: &Path, changes: &Changes) -> Result<()> {
    apply(changes, false).map(drop)
}
pub fn restore_path(_: &Path, changes: &Changes) -> Result<()> {
    apply(changes, true).map(drop)
}
