use super::*;

#[test]
fn preserve_server_and_git_transport() {
    let public = Repository::input("owner/notes", PUBLIC).unwrap();
    assert_eq!(public.git_url(), "https://github.com/owner/notes.git");
    let host = "ghe.example.test";
    let https = Repository::input("owner/notes", host).unwrap();
    assert_eq!(https.web_url(), "https://ghe.example.test/owner/notes");
    for value in [
        "GHE.example.test/owner/notes",
        "https://ghe.example.test/owner/notes.git",
    ] {
        assert_eq!(Repository::input(value, PUBLIC).unwrap(), https);
    }
    for url in [
        "git@ghe.example.test:owner/notes.git",
        "ssh://git@ghe.example.test/owner/notes.git",
    ] {
        let repo = Repository::input(url, PUBLIC).unwrap();
        assert!(repo.ssh());
        assert_eq!(repo.git_url(), url);
        assert_eq!(repo.web_url(), https.web_url());
    }
}

#[test]
fn reject_ambiguous_hosts_credentials_and_arbitrary_paths() {
    for value in [
        "",
        "-repo/notes",
        "https://-/owner/notes",
        "https://gh..example/owner/notes",
        "http://ghe.example/owner/notes",
        "https://ghe.example:8443/owner/notes",
        "https://user@host/owner/notes",
        "ssh://admin@host/owner/notes",
        "git@host:port:owner/notes",
        "https://ghe.example/owner/notes?token=x",
        "owner/notes.git.git",
        "owner/notes#trial-abc",
        "host/owner/../notes",
        "owner/notes\n",
        "gh_1/owner/notes",
        "https://host./owner/notes",
        "owner/$HOME",
    ] {
        assert_eq!(
            Repository::input(value, PUBLIC),
            Err(Error::Invalid),
            "{value}"
        );
    }
}
