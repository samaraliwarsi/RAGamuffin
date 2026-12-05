use std::path::PathBuf;
use std::process::Command;

fn main() {
    slint_build::compile("ui/main.slint").expect("failed to compile ui/main.slint");

    #[cfg(windows)]
    embed_windows_icon();
}

/// Embeds the logo and version information into the binaries so Explorer, the taskbar and
/// shortcuts show the app icon even without a shortcut-specific .ico file.
#[cfg(windows)]
fn embed_windows_icon() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icon = manifest.join("ui").join("icon.ico");
    if !icon.exists() {
        println!("cargo:warning=ui/icon.ico is missing; the executable will have no icon");
        return;
    }
    println!("cargo:rerun-if-changed=ui/icon.ico");

    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe was not found; the executable will have no icon");
        return;
    };

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("out dir"));
    let rc_file = out_dir.join("icon.rc");
    let res_file = out_dir.join("icon.res");
    // Resource scripts treat backslashes as escapes, so use forward slashes for paths.
    let icon_path = icon.display().to_string().replace('\\', "/");

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let mut parts: Vec<u16> = version
        .split('.')
        .filter_map(|part| part.parse().ok())
        .collect();
    while parts.len() < 4 {
        parts.push(0);
    }
    let numeric = format!("{},{},{},{}", parts[0], parts[1], parts[2], parts[3]);

    let script = format!(
        "IDI_ICON1 ICON \"{icon_path}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {numeric}\n\
         PRODUCTVERSION {numeric}\n\
         FILEOS 0x40004\n\
         FILETYPE 0x1\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"FileDescription\", \"RAGamuffin\"\n\
               VALUE \"ProductName\", \"RAGamuffin\"\n\
               VALUE \"FileVersion\", \"{version}\"\n\
               VALUE \"ProductVersion\", \"{version}\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x409, 1200\n\
           END\n\
         END\n"
    );
    std::fs::write(&rc_file, script).expect("write icon.rc");

    let output = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .output();
    match output {
        Ok(output) if output.status.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_file.display());
        }
        Ok(output) => println!(
            "cargo:warning=rc.exe failed; the executable will have no icon: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => {
            println!("cargo:warning=rc.exe could not be run; the executable will have no icon: {error}")
        }
    }
}

#[cfg(windows)]
fn find_rc() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("RC") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    // The Windows SDK installs rc.exe under Windows Kits\10\bin\<version>\<arch>.
    let kits = PathBuf::from(std::env::var("ProgramFiles(x86)").ok()?)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    for version in versions {
        for arch in ["x64", "x86"] {
            let candidate = version.join(arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}
