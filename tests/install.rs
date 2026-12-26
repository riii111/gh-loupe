use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDirectory(PathBuf);

const OLD_SKILL: &str = "---\nname: gh-loupe\n---\n";

impl TempDirectory {
    fn new(case: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "gh-loupe-install-test-{case}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create test directory");
        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove test directory");
    }
}

#[test]
fn installs_binary_and_replaces_the_bundled_skill() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temporary = TempDirectory::new("path with spaces");
    let binary_root = temporary.0.join("binary root");
    let skill_root = temporary.0.join("skill root");
    let temporary_root = temporary.0.join("temporary files");
    let previous_binary = binary_root.join("bin/gh-loupe");
    let previous_skill = skill_root.join("gh-loupe");

    fs::create_dir_all(previous_binary.parent().expect("binary parent"))
        .expect("create previous binary directory");
    fs::create_dir_all(&previous_skill).expect("create previous Skill");
    fs::create_dir(&temporary_root).expect("create temporary root");
    fs::write(&previous_binary, "obsolete binary").expect("write obsolete binary");
    fs::write(previous_skill.join("SKILL.md"), OLD_SKILL).unwrap();
    fs::write(previous_skill.join("obsolete.md"), "obsolete").expect("write obsolete file");

    let output = installer(repository.join("install.sh"), &binary_root, &skill_root)
        .env("TMPDIR", &temporary_root)
        .output()
        .expect("run installer");

    assert!(
        output.status.success(),
        "installer failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("installer stdout is UTF-8");
    let installed_binary = binary_root.join("bin/gh-loupe");
    let displayed_binary = fs::canonicalize(&binary_root)
        .expect("canonicalize binary root")
        .join("bin/gh-loupe");
    let displayed_skill = fs::canonicalize(&skill_root)
        .expect("canonicalize Skill root")
        .join("gh-loupe");
    assert!(stdout.contains(&format!(
        "Binary destination: {}",
        displayed_binary.display()
    )));
    assert!(stdout.contains(&format!("Skill destination: {}", displayed_skill.display())));
    assert!(!previous_skill.join("obsolete.md").exists());
    assert_directories_equal(&repository.join("skills/gh-loupe"), &previous_skill);

    let mut leftovers = directory_entries(&temporary_root);
    if cfg!(target_os = "macos") && temporary_root.join("xcrun_db").is_file() {
        leftovers.retain(|entry| entry != Path::new("xcrun_db"));
    }
    assert!(leftovers.is_empty(), "{leftovers:?}");

    let version = Command::new(installed_binary)
        .arg("--version")
        .output()
        .expect("run installed binary");
    assert!(version.status.success());
    assert_eq!(
        version.stdout,
        format!("gh-loupe {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    assert_no_installer_work(&binary_root.join("bin"));
    assert_no_installer_work(&skill_root);
}

#[test]
fn overlapping_skill_and_repository_preserve_the_checkout_before_build() {
    let temporary = TempDirectory::new("checkout");
    let root = temporary.0.canonicalize().unwrap();
    let parent = root.join("gh-loupe");
    let repository = parent.join("gh-loupe");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::create_dir_all(repository.join("skills/gh-loupe")).unwrap();

    for file in [
        "install.sh",
        "Cargo.toml",
        "skills/gh-loupe/SKILL.md",
        "skills/gh-loupe/VERSION",
    ] {
        fs::copy(source.join(file), repository.join(file)).unwrap();
    }
    fs::write(parent.join("SKILL.md"), OLD_SKILL).unwrap();
    fs::write(repository.join("SKILL.md"), OLD_SKILL).unwrap();
    fs::write(repository.join(".git"), "checkout").unwrap();
    symlink(&repository, root.join("alias")).unwrap();
    let binary_root = root.join("binary");

    for skill_root in [&root, &parent, &root.join("alias/new")] {
        assert_rejected(&repository, &binary_root, skill_root, &repository);
    }

    assert_eq!(fs::read(repository.join(".git")).unwrap(), b"checkout");
    assert!(!repository.join("new").exists());
    assert!(!binary_root.exists());
}

#[test]
fn overlapping_destinations_preserve_the_binary_before_build() {
    let temporary = TempDirectory::new("binary collision");
    let root = temporary.0.canonicalize().unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let bin = root.join("gh-loupe/bin");
    let binary = bin.join("gh-loupe");
    fs::create_dir_all(&bin).unwrap();
    fs::write(root.join("gh-loupe/SKILL.md"), OLD_SKILL).unwrap();
    fs::write(&binary, "previous binary").unwrap();
    symlink(&bin, root.join("bin")).unwrap();

    for skill_root in [&bin, &root] {
        assert_rejected(repository, &root, skill_root, &binary);
        assert_eq!(fs::read(&binary).unwrap(), b"previous binary");
    }
}

#[test]
fn invalid_install_directories_never_fall_back_to_the_parent() {
    let temporary = TempDirectory::new("invalid directory");
    let root = &temporary.0;
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = root.join("file");
    let broken = root.join("broken");
    fs::write(&file, "keep").unwrap();
    symlink(root.join("absent"), &broken).unwrap();
    let cargo = root.join("cargo");
    write_executable(&cargo, "#!/bin/sh\nexit 42\n");

    for invalid in [&file, &broken] {
        for (binary, skill) in [
            (invalid, &root.join("skills")),
            (&root.join("binary"), invalid),
        ] {
            let output = installer(repository.join("install.sh"), binary, skill)
                .current_dir(root)
                .env("CARGO", &cargo)
                .output()
                .unwrap();

            assert_eq!(output.status.code(), Some(1), "{output:?}");
            assert_eq!(output.stdout, b"");
            assert!(String::from_utf8_lossy(&output.stderr).contains(&*invalid.to_string_lossy()));
        }
    }
    assert_eq!(directory_entries(root).len(), 3);
}

#[test]
fn trailing_newlines_in_physical_paths_never_redirect_installation() {
    let temporary = TempDirectory::new("newline");
    let root = &temporary.0;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh");
    let tools = root.join("tools\n");
    let copy = tools.join("install.sh");
    fs::create_dir(&tools).unwrap();
    fs::copy(&script, &copy).unwrap();
    fs::create_dir(root.join("tools")).unwrap();
    symlink(&tools, root.join("bin")).unwrap();
    let skill = root.join("skills");

    for (installer_path, binary) in [
        (&script, root.as_path()),
        (&script, Path::new(".")),
        (&copy, root.as_path()),
    ] {
        let output = installer(installer_path, binary, &skill)
            .current_dir(&tools)
            .env("CARGO", "false")
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(output.stdout, b"");
        assert!(String::from_utf8_lossy(&output.stderr).contains("directory contains a newline"));
        assert!(!skill.exists());
    }
}

#[test]
fn case_variants_collide_only_on_case_insensitive_filesystems() {
    let temporary = TempDirectory::new("case variants");
    let root = temporary.0.canonicalize().unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let skill = root.join("skillroot");
    let parent = root.join("SkillRoot");
    fs::create_dir(&parent).unwrap();
    let binary = parent.join("gh-loupe");

    if skill.exists() {
        assert_rejected(repository, &binary, &skill, &binary.join("bin/gh-loupe"));
        assert_rejected(
            repository,
            &parent.join("New/GH-LOUPE"),
            &skill.join("new"),
            &parent,
        );
        assert_no_installer_work(&parent);
        assert_eq!(directory_entries(&parent), Vec::<PathBuf>::new());
    } else {
        let cargo = root.join("cargo");
        write_executable(&cargo, "#!/bin/sh\nexit 42\n");

        let output = installer(repository.join("install.sh"), &binary, &skill)
            .env("CARGO", cargo)
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(42), "{output:?}");
    }
}

#[test]
fn unrecognized_skill_preserves_existing_files_before_build() {
    let temporary = TempDirectory::new("unrelated");
    let root = temporary.0.canonicalize().unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let destination = root.join("gh-loupe");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("notes"), "keep").unwrap();

    for marker in [None, Some("---\nname: other\n---\nname: gh-loupe\n")] {
        if let Some(contents) = marker {
            fs::write(destination.join("SKILL.md"), contents).unwrap();
        }

        assert_rejected(
            repository,
            &root,
            &root,
            &repository.join("skills/gh-loupe"),
        );

        assert_eq!(fs::read(destination.join("notes")).unwrap(), b"keep");
        assert!(!root.join("bin").exists());
    }
}

fn assert_rejected(repository: &Path, binary_root: &Path, skill_root: &Path, conflict: &Path) {
    let output = installer(repository.join("install.sh"), binary_root, skill_root)
        .env("CARGO", "false")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(output.stdout, b"");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("Skill") && error.contains(&*conflict.to_string_lossy()),
        "{error}"
    );
    if skill_root.is_dir() {
        assert_no_installer_work(skill_root);
    }
}

#[test]
fn build_failure_preserves_existing_destinations() {
    assert_failed_install("build failure", 42, "#!/usr/bin/env bash\nexit 42\n");
}

fn assert_failed_install(case: &str, code: i32, cargo: &str) {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temporary = TempDirectory::new(case);
    let binary_root = temporary.0.join("binary root");
    let skill_root = temporary.0.join("skill root");
    let previous_binary = binary_root.join("bin/gh-loupe");
    let previous_skill_file = skill_root.join("gh-loupe/previous.md");
    let temporary_root = temporary.0.join("temporary files");
    let fake_cargo = temporary.0.join("fake cargo");
    fs::create_dir_all(previous_binary.parent().expect("binary parent"))
        .expect("create binary root");
    fs::create_dir_all(previous_skill_file.parent().expect("Skill parent"))
        .expect("create Skill root");
    fs::write(&previous_binary, "previous binary").expect("write previous binary");
    fs::write(&previous_skill_file, "previous Skill").expect("write previous Skill");
    fs::write(skill_root.join("gh-loupe/SKILL.md"), OLD_SKILL).unwrap();
    fs::create_dir(&temporary_root).expect("create temporary root");
    write_executable(&fake_cargo, cargo);

    let output = installer(repository.join("install.sh"), &binary_root, &skill_root)
        .env("CARGO", &fake_cargo)
        .env("TMPDIR", &temporary_root)
        .output()
        .expect("run installer with fake cargo");

    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert_eq!(
        fs::read_to_string(previous_binary).unwrap(),
        "previous binary"
    );
    assert_eq!(
        fs::read_to_string(previous_skill_file).unwrap(),
        "previous Skill"
    );
    assert_no_installer_work(&binary_root.join("bin"));
    assert_no_installer_work(&skill_root);
    assert_eq!(directory_entries(&temporary_root), Vec::<PathBuf>::new());
}

#[test]
fn missing_bundled_skill_fails_before_installation() {
    let source_repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temporary = TempDirectory::new("missing Skill");
    let repository = temporary.0.join("repository");
    let script = repository.join("install.sh");
    fs::create_dir_all(&repository).expect("create repository");
    fs::copy(source_repository.join("install.sh"), &script).expect("copy installer");

    let binary_root = temporary.0.join("binary root");
    let skill_root = temporary.0.join("skill root");

    let output = installer(&script, &binary_root, &skill_root)
        .output()
        .expect("run installer with missing Skill");

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("bundled gh-loupe Skill is missing"));
    assert!(!binary_root.exists());
    assert!(!skill_root.exists());
}

#[test]
fn version_mismatch_fails_before_installation() {
    let source_repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temporary = TempDirectory::new("version mismatch");
    let repository = temporary.0.join("repository");
    let skill_directory = repository.join("skills/gh-loupe");
    fs::create_dir_all(&skill_directory).expect("create Skill");
    fs::copy(
        source_repository.join("install.sh"),
        repository.join("install.sh"),
    )
    .expect("copy installer");
    fs::copy(
        source_repository.join("Cargo.toml"),
        repository.join("Cargo.toml"),
    )
    .expect("copy Cargo manifest");
    fs::copy(
        source_repository.join("skills/gh-loupe/SKILL.md"),
        skill_directory.join("SKILL.md"),
    )
    .expect("copy bundled Skill");
    fs::write(skill_directory.join("VERSION"), "9.9.9\n").expect("write mismatched Skill version");

    let binary_root = temporary.0.join("binary root");
    let skill_root = temporary.0.join("skill root");
    let previous_binary = binary_root.join("bin/gh-loupe");
    let previous_skill = skill_root.join("gh-loupe/previous.md");
    fs::create_dir_all(previous_binary.parent().expect("binary parent"))
        .expect("create binary root");
    fs::create_dir_all(previous_skill.parent().expect("Skill destination parent"))
        .expect("create Skill root");
    fs::write(&previous_binary, "previous binary").expect("write previous binary");
    fs::write(&previous_skill, "previous Skill").expect("write previous Skill");

    let output = installer(repository.join("install.sh"), &binary_root, &skill_root)
        .output()
        .expect("run installer with mismatched version");

    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Skill version 9.9.9 does not match Cargo package version")
    );
    assert_eq!(
        fs::read_to_string(previous_binary).unwrap(),
        "previous binary"
    );
    assert_eq!(
        fs::read_to_string(previous_skill).unwrap(),
        "previous Skill"
    );
}

#[test]
fn binary_directory_symlink_fails_before_replacement() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temporary = TempDirectory::new("binary directory symlink");
    let binary_root = temporary.0.join("binary root");
    let skill_root = temporary.0.join("skill root");
    let binary_destination = binary_root.join("bin/gh-loupe");
    let binary_target = temporary.0.join("binary target");
    let fake_cargo = temporary.0.join("fake cargo");
    fs::create_dir_all(binary_destination.parent().expect("binary parent"))
        .expect("create binary root");
    fs::create_dir(&binary_target).expect("create binary target");
    std::os::unix::fs::symlink(&binary_target, &binary_destination)
        .expect("create binary destination symlink");
    write_executable(&fake_cargo, "#!/usr/bin/env bash\nexit 42\n");

    let output = installer(repository.join("install.sh"), &binary_root, &skill_root)
        .env("CARGO", &fake_cargo)
        .output()
        .expect("run installer with binary directory symlink");

    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("binary destination is a directory"));
    assert!(
        fs::symlink_metadata(&binary_destination)
            .expect("read binary destination metadata")
            .file_type()
            .is_symlink()
    );
    assert_eq!(directory_entries(&binary_target), Vec::<PathBuf>::new());
}

#[test]
fn later_temporary_directory_failure_removes_earlier_one() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temporary = TempDirectory::new("temporary failure");
    let binary_root = temporary.0.join("binary root");
    let skill_root = temporary.0.join("skill root");
    let temporary_root = temporary.0.join("temporary files");
    let fake_tools = temporary.0.join("fake tools");
    let fake_mktemp = fake_tools.join("mktemp");
    let count_file = temporary.0.join("mktemp count");
    fs::create_dir(&temporary_root).expect("create temporary root");
    fs::create_dir(&fake_tools).expect("create fake tools directory");
    write_executable(
        &fake_mktemp,
        "#!/usr/bin/env bash\ncount=$(cat \"$MKTEMP_COUNT_FILE\" 2>/dev/null || echo 0)\nprintf '%s' \"$((count + 1))\" >\"$MKTEMP_COUNT_FILE\"\nif ((count == 0)); then\n  path=\"$TMPDIR/observed-cargo-work\"\n  mkdir \"$path\"\n  printf '%s\\n' \"$path\"\n  exit 0\nfi\nexit 43\n",
    );

    let mut search_paths = vec![fake_tools];
    search_paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").expect("PATH is set"),
    ));
    let search_path = std::env::join_paths(search_paths).expect("join PATH");

    let output = installer(repository.join("install.sh"), &binary_root, &skill_root)
        .env("PATH", search_path)
        .env("TMPDIR", &temporary_root)
        .env("MKTEMP_COUNT_FILE", count_file)
        .output()
        .expect("run installer with failing mktemp");

    assert_eq!(output.status.code(), Some(43));
    assert!(!temporary_root.join("observed-cargo-work").exists());
    assert_no_installer_work(&binary_root.join("bin"));
    assert_no_installer_work(&skill_root);
}

#[test]
fn staging_validation_failure_preserves_existing_destinations() {
    assert_failed_install(
        "staging failure",
        1,
        "#!/usr/bin/env bash\nroot=\nwhile (($# > 0)); do\n  if [[ $1 == --root ]]; then\n    root=$2\n    shift 2\n  else\n    shift\n  fi\ndone\nmkdir -p \"$root/bin\"\ncat >\"$root/bin/gh-loupe\" <<'EOF'\n#!/usr/bin/env bash\nprintf '%s\\n' 'gh-loupe invalid'\nEOF\nchmod +x \"$root/bin/gh-loupe\"\n",
    );
}

fn assert_directories_equal(expected: &Path, actual: &Path) {
    let mut expected_entries = directory_entries(expected);
    let mut actual_entries = directory_entries(actual);
    expected_entries.sort();
    actual_entries.sort();
    assert_eq!(expected_entries, actual_entries);

    for entry in expected_entries {
        let expected_path = expected.join(&entry);
        let actual_path = actual.join(&entry);
        if expected_path.is_dir() {
            assert!(
                actual_path.is_dir(),
                "{} is not a directory",
                actual_path.display()
            );
            assert_directories_equal(&expected_path, &actual_path);
        } else {
            assert_eq!(
                fs::read(&expected_path).expect("read expected file"),
                fs::read(&actual_path).expect("read actual file"),
                "file differs: {}",
                entry.display()
            );
        }
    }
}

fn directory_entries(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .expect("read directory")
        .map(|entry| PathBuf::from(entry.expect("read directory entry").file_name()))
        .collect()
}

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).expect("write executable");
    let mut permissions = fs::metadata(path)
        .expect("read executable metadata")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).expect("make file executable");
}

fn assert_no_installer_work(directory: &Path) {
    assert!(
        directory_entries(directory)
            .iter()
            .all(|entry| !entry.to_string_lossy().starts_with(".gh-loupe.install.")),
        "installer work directory remains in {}",
        directory.display()
    );
}

fn installer(script: impl AsRef<Path>, binary_root: &Path, skill_root: &Path) -> Command {
    let mut command = Command::new("bash");
    command
        .arg(script.as_ref())
        .arg("--binary-root")
        .arg(binary_root)
        .arg("--skill-root")
        .arg(skill_root);
    command
}
