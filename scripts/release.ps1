param(
    [Parameter(Mandatory = $true)][string]$Version,
    # Optional message stored on the annotated tag and prepended to the GitHub Release notes.
    [string]$Notes = "",
    [switch]$SkipChecks,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$repoRoot = Split-Path -Parent $PSScriptRoot
$utf8 = [Text.UTF8Encoding]::new($false)
$versionFiles = @(
    "Cargo.toml",
    "package.json",
    "src-tauri/tauri.conf.json"
)

function Invoke-Native([string]$what, [scriptblock]$run) {
    Write-Host "== $what"
    & $run
    if ($LASTEXITCODE -ne 0) {
        throw "$what failed (exit $LASTEXITCODE)"
    }
}

function Read-Text([string]$path) {
    return [IO.File]::ReadAllText((Join-Path $repoRoot $path))
}

Push-Location $repoRoot
$bumped = $false
try {
    # -- Preflight
    if ($Version -notmatch '^\d+\.\d+\.\d+$') {
        throw "Version must look like 1.2.3, got '$Version'"
    }
    $current = [string](Read-Text "src-tauri/tauri.conf.json" | ConvertFrom-Json).version
    if ([version]$Version -le [version]$current) {
        throw "Version $Version is not newer than the current $current"
    }
    $branch = git rev-parse --abbrev-ref HEAD
    if ($branch -ne "main") {
        throw "Release from main, not '$branch'"
    }
    if (git status --porcelain) {
        throw "The working tree isn't clean; commit or stash first"
    }
    Invoke-Native "git fetch" { git fetch --quiet --tags origin }
    if ((git rev-parse HEAD) -ne (git rev-parse origin/main)) {
        throw "main isn't in sync with origin/main; pull or push first"
    }
    if (git tag --list "v$Version") {
        throw "Tag v$Version already exists"
    }
    foreach ($file in $versionFiles) {
        if ((Read-Text $file) -notmatch "(?m)^\s*`"?version`"?\s*[:=]\s*`"$([regex]::Escape($current))`"") {
            throw "$file doesn't hold version $current"
        }
    }
    Write-Host "Preparing release $current -> $Version (tag v$Version)"
    if ($DryRun) {
        Write-Host "Dry run: preflight passed, nothing changed."
        return
    }

    # -- Checks
    if (-not $SkipChecks) {
        Invoke-Native "cargo fmt" { cargo fmt --all --check }
        Invoke-Native "cargo clippy" { cargo clippy --workspace --all-targets -- -D warnings }
        Invoke-Native "cargo test" { cargo test --workspace }
        Invoke-Native "svelte-check" { pnpm check }
        Invoke-Native "vitest" { pnpm test }
    }

    # -- Bump (only the first version line of each file: the package's own)
    foreach ($file in $versionFiles) {
        $text = Read-Text $file
        $pattern = "(?m)^(\s*`"?version`"?\s*[:=]\s*`")$([regex]::Escape($current))`""
        $text = ([regex]$pattern).Replace($text, "`${1}$Version`"", 1)
        [IO.File]::WriteAllText((Join-Path $repoRoot $file), $text, $utf8)
    }
    $bumped = $true
    Invoke-Native "cargo update (workspace versions)" { cargo update --workspace --quiet }

    # -- Commit, tag, push (GitHub Actions builds and publishes on v* tags)
    Invoke-Native "git commit" { git add -- $versionFiles Cargo.lock; git commit --quiet -m "Release v$Version" }
    $bumped = $false
    $trimmedNotes = $Notes.Trim()
    if ($trimmedNotes) {
        Invoke-Native "git tag" { git tag -a "v$Version" -m $trimmedNotes }
    } else {
        Invoke-Native "git tag" { git tag "v$Version" }
    }
    Invoke-Native "git push" { git push --quiet origin main "v$Version" }
    Write-Host "Pushed v$Version. Watch the Release workflow at https://github.com/HappyRave/Parcel/actions"
} catch {
    if ($bumped) {
        Write-Host "Restoring the version files after the failure."
        git checkout -- $versionFiles Cargo.lock
    }
    throw
} finally {
    Pop-Location
}
