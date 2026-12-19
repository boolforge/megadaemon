fn run(args: &[String]) -> i32 {
    let msg = if args.is0_empty() { "" } else { &args[0] };
    let git_args: Vec<String> = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        Vec::new()
    };

    for i in 1..=12 {
        let _ = std::fs::write("/tmp/git-add.err", "");
        let add_status = Command::new("git")
            .arg("add")
            .arg("--")
            .args(&git_args)
            .stderr(std::fs::File::create("/tmp/git-add.err").unwrap())
            .status();

        let commit_err_file = std::fs::File::create("/tmp/git-commit.err").unwrap();
        let commit_status = Command::new("git")
            .arg("commit")
            .arg("-m")
            .arg(msg)
            .arg("-m")
            .arg("Co-Authored-By: Mavis <mavis@agy.internal>")
            .stderr(commit_err_file)
            .status();

        if let Ok(status) = commit_status {
            if status.success() {
                println!("COMMIT OK (intento {})", i);
                return 0;
            }
        }

        let grep_status = Command::new("grep")
            .arg("-q")
            .arg("nothing to commit")
            .arg("/tmp/git-commit.err")
            .status();

        if let Ok(status) = grep_status {
            if status.success() {
                println!("nada que commitear");
                return 0;
            }
        }

        let _ = Command::new("sleep").arg("3").status();
    }

    println!("FALLO tras 12 intentos");
    1
}
