#requires -Version 7.4
param([Parameter(Mandatory)][string]$Version, [switch]$DryRun)
. "$PSScriptRoot/dev-common.ps1"
Initialize-CargoPath
Push-Location -LiteralPath $root
try {
    if ((git branch --show-current) -cne 'main' -or (git status --porcelain)) {
        throw 'Release requires a clean main branch.'
    }
    $package = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0]
    $v = [semver]$package.version
    $next = switch ($Version) {
        'patch' { "$($v.Major).$($v.Minor).$($v.Patch + 1)" }
        'minor' { "$($v.Major).$($v.Minor + 1).0" }
        'major' { "$($v.Major + 1).0.0" }
        default { $Version }
    }
    if (([semver]$next).ToString() -cne $next -or [semver]$next -le $v) {
        throw 'Expected a higher SemVer.'
    }
    $tag = "v$next"
    if (git tag --list $tag) { throw "Tag $tag already exists." }
    $previous = git tag --merged HEAD --list 'v*' --sort=-creatordate |
        Where-Object {
            $value = $_.Substring(1) -as [semver]
            $value -and $value.ToString() -ceq $_.Substring(1)
        } | Select-Object -First 1
    $range = if ($previous) { "$previous..HEAD" } else { 'HEAD' }
    $notes = @(git log '--format=- %s (%h)' $range |
        Where-Object { $_ -cnotmatch '^- chore\(release\): v\d+\.\d+\.\d+[-+.0-9A-Za-z]* \([0-9a-f]+\)$' })
    if (!$notes.Count) { throw 'No changes to release.' }
    $section = "## $tag · $(Get-Date -Format yyyy-MM-dd)`n`n$($notes -join "`n")`n"
    if ($DryRun) { $section; return }

    $manifest = Get-Content Cargo.toml -Raw
    $from = 'version = "' + $package.version + '"'
    if ([regex]::Matches($manifest, [regex]::Escape($from)).Count -ne 1) {
        throw 'Expected a unique package version.'
    }
    $manifest.Replace($from, "version = `"$next`"") | Set-Content Cargo.toml -NoNewline
    $old = if (Test-Path CHANGELOG.md) { Get-Content CHANGELOG.md -Raw } else { '' }
    "$section`n$old" | Set-Content CHANGELOG.md -NoNewline
    cargo metadata --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc | Out-Null
    & "$PSScriptRoot/check.ps1"
    git add -- Cargo.toml Cargo.lock CHANGELOG.md
    git commit -m "chore(release): $tag"
    git tag -a $tag -m "Atmosphere Desktop $tag"
} finally { Pop-Location }
