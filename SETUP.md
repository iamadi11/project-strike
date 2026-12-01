# Owner setup (one time, ~1 hour)

Claude prepares scripts for these steps but **must not run the ones that change repository security settings** —
that is the point of the governance model. You run them.

## 1. Install on your Mac
See `docs/COSTS_AND_PREREQUISITES.md` §3 (rustup + targets, Android Studio/NDK, Xcode, git-lfs, gh, just, Blender,
Claude Code). Run `./strike doctor` afterwards — it reports anything missing.

## 2. Create the GitHub repository
```bash
gh repo create project-strike --public   # or --private (see COSTS doc §2)
git remote add origin git@github.com:<you>/project-strike.git
git push -u origin main
git switch -c dev && git push -u origin dev
gh repo edit --default-branch dev --enable-auto-merge --delete-branch-on-merge
```

## 3. CODEOWNERS
Replace `@OWNER` in `.github/CODEOWNERS` with your GitHub username (Claude will have created the file).

## 4. Branch protection (you run this — Claude generated it)
```bash
tools/setup/protect_branches.sh <you>/project-strike
```
It configures:
- `dev`: require PR, require status check `gates / pr`, require Code Owner review, dismiss stale approvals,
  block force-push/deletion.
- `main`: restrict pushes to the release GitHub App, require linear history, block force-push/deletion.
Then verify: `tools/setup/verify_protection.sh <you>/project-strike` (read-only; Claude can run this one).

## 5. Release identity (GitHub App)
Create a GitHub App (Settings → Developer settings → GitHub Apps) with *Contents: read & write* and
*Pull requests: read*, install it on the repo, and add `RELEASE_APP_ID` + `RELEASE_APP_PRIVATE_KEY` as secrets in a
GitHub Environment named `release` that is restricted to the `main` branch.

## 6. (Optional) Self-hosted runner on your Mac
Needed for iOS builds from M1 and useful for heavy jobs on a private repo:
Settings → Actions → Runners → New self-hosted runner (macOS) → label it `mac-self`. Keep the Mac awake overnight.

## 7. (Optional) Blender MCP
```bash
claude mcp add blender uvx mcp-for-blender
```
and install the Blender add-on from the project's README. Lets Claude create/inspect 3D content in Blender.

## 8. Start Claude
Open Claude Code in the repo (Opus, high effort) and run `./strike status`. To approve governance PRs, review and
approve them on GitHub — that's your main recurring job.
