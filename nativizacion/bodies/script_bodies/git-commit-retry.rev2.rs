fn run(args: &[String]) -> i32 {
    if args.is_empty() {
        return 1;
    }
    let msg = &args[0];
    let rest = &args[1..];

    for i in 1..=12 {
        let _ = Command::new("git")
            .arg("add")
            .arg("--")
            .args(rest)
            .stderr(std::fs::File::create("/tmp/git-add.err").unwrap())
            .status();

        let commit_status = Command::new("git")
            .arg("commit")
            .arg("-m")
            .arg(msg)
            .arg("-m")
            .arg("Co-Authored-By: Mavis <mavis@agy.internal>")
            .stderr(std::fs::File::create("/tmp/git-commit.err").unwrap())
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
