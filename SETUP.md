# Owner setup (one time, ~1 hour)

Claude prepares scripts for these steps but **must not run the ones that change repository security settings** —
that is the point of the governance model. You run them.

## 1. Install on your Mac
See `docs/COSTS_AND_PREREQUISITES.md` §3 (rustup + targets, Android Studio/NDK, Xcode, git-lfs, gh, just, Blender,
Claude Code). Run `./strike doctor` afterwards — it reports anything missing.

## 2. Create the GitHub repository
First put the reviewed bootstrap on `main` (the release workflow, judge and CODEOWNERS must exist on `main`
before it is locked — afterwards only the release app can update it). Replace `@OWNER` in `.github/CODEOWNERS`
before this (§3).
```bash
git switch main && git merge --ff-only bootstrap/m0
gh repo create project-strike --public   # or --private (see COSTS doc §2)
git remote add origin git@github.com:<you>/project-strike.git
git push -u origin main
git switch -c dev && git push -u origin dev
gh repo edit --default-branch dev --enable-auto-merge --delete-branch-on-merge
```

## 3. CODEOWNERS, owner variable, and Claude's GitHub identity
- Replace `@OWNER` in `.github/CODEOWNERS` with your GitHub username (this is itself a governance change: do it in
  the bootstrap merge).
- Tell CI who the owner is (pr.yml reads it to detect your approval):
  `gh variable set STRIKE_OWNER --body <your-username> -R <you>/project-strike`
- **Give Claude its own GitHub identity.** GitHub never lets a PR's author approve it, so if Claude opens PRs with
  *your* `gh` login you cannot approve governance PRs. Free options: a second ("machine user") GitHub account added
  as a collaborator with Write access, logged in via `gh auth login` on the Mac Claude runs on. Never give it admin.

## 4. Branch protection (you run this — Claude generated it)
```bash
tools/setup/protect_branches.sh <you>/project-strike <release-app-id>
```
It configures:
- `dev`: require PR, require status checks `gates / pr` and `gates / governance`, require Code Owner review, dismiss stale approvals,
  block force-push/deletion.
- `main`: restrict pushes to the release GitHub App, require linear history, block force-push/deletion.
- tags `v*` and `rc/*`: only the release GitHub App may create/update/delete them.
Then verify: `tools/setup/verify_protection.sh <you>/project-strike` (read-only; Claude can run this one).

## 5. Release identity (GitHub App)
Create a GitHub App (Settings → Developer settings → GitHub Apps) with *Contents: read & write* and
*Pull requests: read*, install it on the repo, and add `RELEASE_APP_CLIENT_ID` (the app's **Client ID**) +
`RELEASE_APP_PRIVATE_KEY` as secrets in a GitHub Environment named `release` that is restricted to the `main`
branch. Pass the app's numeric **App ID** (App settings → About) as the second argument of `protect_branches.sh` so only it may update `main`.

## 6. (Optional) Self-hosted runner on your Mac
Needed for iOS builds from M1 and useful for heavy jobs on a private repo:
Settings → Actions → Runners → New self-hosted runner (macOS) → label it `mac-self`. Keep the Mac awake overnight.
So the nightly can tell whether the runner is online (and report the iOS gate as *not executed* instead of hanging),
create a fine-grained token for this repo only with **Administration: read-only** and store it as the repository
secret `RUNNER_STATUS_TOKEN`. Without it the iOS part is always reported not executed.

## 7. (Optional) Blender MCP
```bash
claude mcp add blender uvx mcp-for-blender
```
and install the Blender add-on from the project's README. Lets Claude create/inspect 3D content in Blender.

## 8. Start Claude
Open Claude Code in the repo (Opus, high effort) and run `./strike status`. To approve governance PRs, review and
approve them on GitHub — that's your main recurring job.
