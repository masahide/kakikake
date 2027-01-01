"""Publish only the six files verified by the read-only build workflow."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import sys


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_version(tag):
    n = r"(?:0|[1-9][0-9]*)"
    require(len(tag) <= 64 and re.fullmatch(
        rf"v{n}\.{n}\.{n}(?:-[a-z][a-z0-9]*(?:\.{n})?)?", tag
    ), "Expected a version like v1.2.3 or v1.2.3-preview.1")


def checksums(folder, version, expected):
    names = {"install.sh", "install.ps1"}
    for suffix in ("windows-x64.zip", "macos-arm64.tar.gz", "ubuntu-x86_64.tar.gz"):
        names.add(f"kakikake-{version}-{suffix}")
    require({p.name for p in folder.iterdir()} == names | {"SHA256SUMS"}, "Unexpected release files")
    require(all(p.is_file() and not p.is_symlink() for p in folder.iterdir()), "Invalid release file")
    hashes = {n: hashlib.sha256((folder / n).read_bytes()).hexdigest() for n in sorted(names)}
    manifest = "".join(f"{h}  {name}\n" for name, h in hashes.items()).encode()
    require((folder / "SHA256SUMS").read_bytes() == manifest, "File checksum mismatch")
    hashes["SHA256SUMS"] = hashlib.sha256(manifest).hexdigest()
    require(hashes["SHA256SUMS"] == expected, "Manifest differs from the tested build")
    return hashes


def request(method, path, data=None, *, missing=False):
    # The authenticated client never follows redirects or server-supplied URLs.
    upload = isinstance(data, bytes)
    host = "uploads.github.com" if upload else "api.github.com"
    headers = {
        "Authorization": "Bearer " + os.environ["GH_TOKEN"],
        "Accept": "application/vnd.github+json",
        "User-Agent": "Kakikake-Publish",
        "Content-Type": "application/octet-stream" if upload else "application/json",
    }
    body = json.dumps(data).encode() if data is not None and not upload else data
    conn = http.client.HTTPSConnection(host, timeout=90)
    try:
        conn.request(method, f"/repos/{os.environ['GITHUB_REPOSITORY']}/{path}", body, headers)
        response = conn.getresponse()
        payload = response.read()
        if missing and response.status == 404:
            return None
        require(200 <= response.status < 300, f"{method} {path} failed with HTTP {response.status}")
        return json.loads(payload)
    finally:
        conn.close()


def find_release(api, tag):
    # List also includes unpublished drafts for the workflow's write token.
    page = 1
    while True:
        rows = api("GET", f"releases?per_page=100&page={page}")
        matches = [r for r in rows if r["tag_name"] == tag]
        require(len(matches) <= 1, f"Ambiguous drafts for {tag}")
        if matches:
            return matches[0]
        if len(rows) < 100:
            return None
        page += 1


def check_assets(release, hashes, complete):
    present = set()
    for asset in release["assets"]:
        name = asset["name"]
        require(name in hashes and name not in present, f"Unexpected asset {name}")
        require(asset["state"] == "uploaded" and asset["digest"] == "sha256:" + hashes[name],
                f"Refusing to overwrite unverified asset {name}")
        present.add(name)
    if complete:
        require(present == hashes.keys(), "Missing release assets")
    return present


def is_newer(tag, latest):
    if "-" in tag:
        return False
    if not latest:
        return True
    current = latest["tag_name"]
    check_version(current)
    require("-" not in current, "Unexpected latest prerelease")
    return tuple(map(int, tag[1:].split("."))) > tuple(map(int, current[1:].split(".")))


def publish(api, folder, tag, commit, manifest):
    check_version(tag)
    hashes = checksums(folder, tag, manifest)
    ref = f"git/ref/tags/{tag}"
    # GitHub may ignore target_commitish for an existing tag. Bind our draft
    # to the exact verified build, including when an interrupted upload resumes.
    marker = f"<!-- kakikake {commit} SHA256SUMS {manifest} -->"

    def verify_tag(value):
        require(value["object"]["type"] == "commit" and value["object"]["sha"] == commit,
                f"{tag} does not point to the tested commit")

    def verify_draft(value):
        require(value["draft"] and value["tag_name"] == tag and
                value["prerelease"] == ("-" in tag) and
                (value.get("body") or "").startswith(marker),
                "The draft does not match the tested build")

    release = find_release(api, tag)
    existing = api("GET", ref, missing=True)
    if existing is None:
        require(release is None, "Release exists without its original tag")
        existing = api("POST", "git/refs", {"ref": f"refs/tags/{tag}", "sha": commit})
    verify_tag(existing)
    if release is None:
        release = api("POST", "releases", {
            "tag_name": tag, "name": f"Kakikake {tag}", "target_commitish": commit,
            "body": marker + "\n\n",
            "draft": True, "prerelease": "-" in tag, "generate_release_notes": True,
        })
    require(release["tag_name"] == tag and release["prerelease"] == ("-" in tag),
            "Unexpected release identity")
    if release["draft"]:
        verify_draft(release)
        path = f"releases/{int(release['id'])}"
        present = check_assets(release, hashes, False)
        for name in sorted(hashes.keys() - present):
            api("POST", f"{path}/assets?name={name}", (folder / name).read_bytes())
        draft = api("GET", path)
        verify_draft(draft)
        check_assets(draft, hashes, True)
        latest = api("GET", "releases/latest", missing=True)
        make_latest = is_newer(tag, latest)
        verify_tag(api("GET", ref))
        api("PATCH", path, {"draft": False, "make_latest": str(make_latest).lower()})

    # Retrying an already published build is read-only.
    published = api("GET", f"releases/tags/{tag}")
    require(not published["draft"] and published["id"] == release["id"] and
            published["tag_name"] == tag and published["prerelease"] == ("-" in tag),
            "Incorrect published release")
    verify_tag(api("GET", ref))
    check_assets(published, hashes, True)
    for asset in published["assets"]:
        require(asset["browser_download_url"].endswith(f"/releases/download/{tag}/{asset['name']}"),
                "Unexpected release URL")
    return published["html_url"]


if __name__ == "__main__":
    version = os.environ["KAKIKAKE_RELEASE"]
    if sys.argv[1:] == ["--check-version"]:
        # Normalize operator input once. Stored tags and release files still have
        # to match the exact version emitted by this step.
        version = version.strip()
        try:
            check_version(version)
        except ValueError as error:
            sys.exit(f"{error}. Select Run workflow to enter a corrected version.")
        print(version)
        sys.exit(0)
    require(len(sys.argv) == 1 and os.environ.get("GITHUB_REF") == "refs/heads/main"
            and os.environ.get("GITHUB_EVENT_NAME") == "workflow_dispatch",
            "Publish only from a manual run on main")
    url = publish(request, Path("dist"), version, os.environ["GITHUB_SHA"], os.environ["MANIFEST"])
    print(url)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as report:
        report.write(f"Verified all six assets on [Kakikake {version}]({url}).\n")
