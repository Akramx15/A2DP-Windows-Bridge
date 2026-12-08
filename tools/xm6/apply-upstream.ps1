#Requires -Version 5.1
<#
.SYNOPSIS
Bring the xm6 spatial-engine feature onto a new upstream BlueCaster release.

.DESCRIPTION
One command per upstream update:

    powershell -ExecutionPolicy Bypass -File tools/xm6/apply-upstream.ps1

What it does, in order:
  1. ensures the `upstream` remote points to SeiyaFunaokaJP/BlueCaster and fetches tags,
  2. resolves the target tag (newest v* unless -Tag is given),
  3. refuses to run on a dirty tree,
  4. creates upstream-sync/<tag> from the feature branch (default: feat/xm6 or current branch)
     and merges the upstream tag (conflicts are left in place, nothing is thrown away),
  5. checks the language files after the merge (python tools/check_lang.py),
  6. optionally runs MSVC workspace gates (-Test: cargo fmt, clippy, cargo test),
  7. builds the three GPUI / Rust executables in release profile with MSVC:
     bluecaster-core-exe, bluecaster-driver, bluecaster-ui,
  8. copies bluecaster.exe, bluecaster-core.exe, bluecaster-driver.exe into
     $env:LOCALAPPDATA\BlueCaster, keeping *.bak copies of the previous binaries,
  9. optionally re-verifies the spatial stages byte-for-byte.

Nothing is pushed. Review the merge, then merge upstream-sync/<tag> into feat/xm6 and push.

.PARAMETER Tag
Upstream tag to move onto, e.g. v3.1.3. Default: newest upstream v* tag (excluding -xm6*).

.PARAMETER From
Feature branch to merge onto. Default: feat/xm6 if present, else the current branch.

.PARAMETER SkipBuild
Only do the git work (fetch, branch, merge, language check).

.PARAMETER SkipInstall
Build but do not touch the installed application.

.PARAMETER Test
Also run the repository checks before building (cargo fmt, clippy, cargo test, check_lang).

.PARAMETER EngineDir
Engine clone used for the final byte-exact stage verification.
Default: the sibling of this repository, i.e. <parent>\xm6-spatial-linux.

.PARAMETER Toolchain
Optional rustup toolchain override (e.g. 'stable-x86_64-pc-windows-msvc').
Default '' uses the active default MSVC toolchain.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File tools/xm6/apply-upstream.ps1 -Tag v3.1.3
#>
[CmdletBinding()]
param(
    [string]$Tag,
    [string]$From,
    [string]$EngineDir,
    [string]$Toolchain = '',
    [switch]$SkipBuild,
    [switch]$SkipInstall,
    [switch]$Test
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repo = (git -C $PSScriptRoot rev-parse --show-toplevel).Trim()
Set-Location $repo

$tc = @()
if ($Toolchain) {
    & rustc "+$Toolchain" --version 2>$null | Out-Null
    if ($LASTEXITCODE) {
        Write-Host "toolchain $Toolchain is not installed; using the default MSVC toolchain" -ForegroundColor Yellow
    }
    else { $tc = @("+$Toolchain") }
}

function Step($text) { Write-Host "`n== $text" -ForegroundColor Cyan }
function Fail($text) { Write-Host "error: $text" -ForegroundColor Red; exit 1 }

$dirty = git status --porcelain --untracked-files=no
if ($dirty) {
    Fail 'the working tree has uncommitted changes; commit or stash them first'
}

if (-not $From) { $From = (git rev-parse --abbrev-ref HEAD).Trim() }
if ($From -eq 'HEAD') { Fail 'detached HEAD: pass -From <feature-branch>' }

$upstreamUrl = 'https://github.com/SeiyaFunaokaJP/BlueCaster.git'
$remotes = git remote
if ($remotes -notcontains 'upstream') {
    git remote add upstream $upstreamUrl
}

Step 'fetching upstream (SeiyaFunaokaJP/BlueCaster)'
git fetch upstream --tags --prune
if ($LASTEXITCODE) { Fail 'git fetch upstream failed' }

if (-not $Tag) {
    $Tag = (git tag --list 'v*' --sort=-v:refname | Where-Object { $_ -notmatch '-xm6' } | Select-Object -First 1)
    if (-not $Tag) { Fail 'no upstream tags found' }
}
git rev-parse --verify --quiet "refs/tags/$Tag" | Out-Null
if ($LASTEXITCODE) { Fail "unknown tag $Tag" }

$branch = "upstream-sync/$Tag"
Step "creating $branch from $From (merging $Tag)"
git rev-parse --verify --quiet "refs/heads/$branch" | Out-Null
if ($LASTEXITCODE -eq 0) {
    Write-Host "branch $branch already exists; checking it out as is" -ForegroundColor Yellow
    git checkout $branch
    if ($LASTEXITCODE) { Fail "cannot check out $branch" }
}
else {
    git checkout -b $branch $From
    if ($LASTEXITCODE) { Fail "cannot create $branch from $From" }

    git merge --no-ff --no-commit "$Tag"
    if ($LASTEXITCODE) {
        $conflicts = git diff --name-only --diff-filter=U
        Write-Host "`nmerge stopped on conflicts:" -ForegroundColor Yellow
        $conflicts | ForEach-Object { Write-Host "  $_" }
        Write-Host @"

Resolve them (tip: python tools/xm6/sync_upstream.py --fix-lang for app/lang/*.json,
and `cargo test -p ipc --locked export_bindings` for app/src/crates/ipc/bindings), then:

    git add -A
    git commit
    powershell -ExecutionPolicy Bypass -File tools/xm6/apply-upstream.ps1 -Tag $Tag -From $From -SkipBuild

Nothing was pushed and no file was thrown away.
"@
        exit 2
    }
    $message = @"
Merge upstream $Tag into the xm6 feature

Merged $Tag (SeiyaFunaokaJP/BlueCaster) into $From.
"@
    if (Test-Path (Join-Path $repo '.git/MERGE_HEAD')) {
        git commit -q -m $message
        if ($LASTEXITCODE) { Fail 'git commit failed' }
    }
    else {
        Write-Host "  $Tag is already contained in $From; nothing to merge" -ForegroundColor Yellow
    }
}

Step 'checking the language files'
python tools/check_lang.py
if ($LASTEXITCODE) { Fail 'tools/check_lang.py failed: a new label has a format error or hint length violation' }

if ($SkipBuild) {
    Write-Host "`ngit work done on $branch; build skipped by -SkipBuild" -ForegroundColor Green
    exit 0
}

if ($Test) {
    Step 'repository checks (MSVC)'
    cargo @tc fmt --all --check
    if ($LASTEXITCODE) { Fail 'cargo fmt --all --check failed' }
    cargo @tc clippy --workspace --all-targets --locked -- -D warnings
    if ($LASTEXITCODE) { Fail 'clippy failed' }
    cargo @tc test --workspace --locked
    if ($LASTEXITCODE) { Fail 'cargo test failed' }
}

Step 'building the executables (GPUI + core + driver)'
cargo @tc build --release --locked -p bluecaster-core-exe -p bluecaster-driver -p bluecaster-ui
if ($LASTEXITCODE) { Fail 'cargo build failed' }

$artifacts = @('bluecaster.exe', 'bluecaster-core.exe', 'bluecaster-driver.exe')
foreach ($name in $artifacts) {
    if (-not (Test-Path "target/release/$name")) { Fail "missing target/release/$name" }
}

if ($SkipInstall) {
    Write-Host "`nbuilt target/release/*.exe; install skipped by -SkipInstall" -ForegroundColor Green
    exit 0
}

$install = Join-Path $env:LOCALAPPDATA 'BlueCaster'
if (-not (Test-Path $install)) {
    Write-Host "`nno installation at $install; creating folder and copying target/release/*.exe" -ForegroundColor Yellow
    New-Item -ItemType Directory -Force $install | Out-Null
}

Step "installing into $install"
if (Get-Process bluecaster, bluecaster-core, bluecaster-driver -ErrorAction SilentlyContinue) {
    Write-Host 'closing the running application' -ForegroundColor Yellow
    Get-Process bluecaster, bluecaster-core, bluecaster-driver -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Seconds 2
}
foreach ($name in $artifacts) {
    $target = Join-Path $install $name
    if (Test-Path $target) { Copy-Item $target "$target.bak" -Force }
    Copy-Item "target/release/$name" $target -Force
    Write-Host "  $name"
}

Step 're-verifying the spatial stages'
if (-not $EngineDir) { $EngineDir = Join-Path (Split-Path $repo -Parent) 'xm6-spatial-linux' }
$verifier = Join-Path $EngineDir 'engine/win-port/qa/verify_win_pcm.py'
if (Test-Path $verifier) {
    python $verifier
    if ($LASTEXITCODE) { Write-Host 'stage PCM differs: investigate before listening' -ForegroundColor Yellow }
}
else {
    Write-Host "skipped: $verifier not found (pass -EngineDir or clone xm6-spatial-linux beside this repository)" -ForegroundColor Yellow
}

Write-Host @"

Done. $branch is ready but not pushed:

    git checkout feat/xm6 && git merge --no-ff $branch
    git push -u origin feat/xm6

Then start BlueCaster ($install\bluecaster.exe) and select your XM6 profile.
"@ -ForegroundColor Green
