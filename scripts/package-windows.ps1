<#
.SYNOPSIS
    Builds, smoke-checks, and packages Outspike for Windows (portable ZIP + optional Inno Setup installer).

.DESCRIPTION
    Compatible with both Windows PowerShell 5.1 and PowerShell 7+.
    Enforces WIN-BC-04 (marker-file GUI smoke test with 30s timeout) and WIN-BC-07 (static CRT linking).
#>
param(
    [string]$Target = "x86_64-pc-windows-msvc",
    [switch]$SkipSmoke,
    [switch]$BuildInstaller
)

$ErrorActionPreference = "Stop"

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Label,
        [Parameter(Mandatory = $true)]
        [scriptblock]$Command
    )
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Label failed with exit code $LASTEXITCODE"
    }
}

function Restore-EnvVar {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Name,
        $OriginalValue
    )
    if ($null -eq $OriginalValue) {
        Remove-Item "Env:$Name" -ErrorAction SilentlyContinue
    } else {
        Set-Item "Env:$Name" -Value $OriginalValue
    }
}

function Write-Sha256File {
    param(
        [Parameter(Mandatory = $true)]
        [string]$FilePath
    )
    $hash = (Get-FileHash -Path $FilePath -Algorithm SHA256).Hash.ToLowerInvariant()
    $leaf = Split-Path -Leaf $FilePath
    $shaPath = "$FilePath.sha256"
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($shaPath, "$hash  $leaf`n", $utf8NoBom)
    Write-Host "SHA256 ($leaf): $hash"
}

function Get-WorkspaceVersion {
    param(
        [Parameter(Mandatory = $true)]
        [string]$CargoTomlPath
    )
    $inWorkspacePkg = $false
    foreach ($line in Get-Content -Path $CargoTomlPath) {
        $trimmed = $line.Trim()
        if ($trimmed -match '^\[(.+)\]$') {
            $inWorkspacePkg = ($Matches[1] -eq "workspace.package")
            continue
        }
        if ($inWorkspacePkg -and $trimmed -match '^version\s*=\s*"([^"]+)"') {
            return $Matches[1]
        }
    }
    throw "Could not parse version from [workspace.package] in $CargoTomlPath"
}

function Find-IsccExecutable {
    $fromPath = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($null -ne $fromPath) {
        return $fromPath.Source
    }
    $candidates = @(
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
    )
    foreach ($candidate in $candidates) {
        if (-not [string]::IsNullOrWhiteSpace($candidate) -and (Test-Path -LiteralPath $candidate)) {
            return $candidate
        }
    }
    return $null
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$origRustflags = $env:RUSTFLAGS
$origSmokeTest = $env:OUTSPIKE_SMOKE_TEST
$origConfigDir = $env:OUTSPIKE_CONFIG_DIR
$origMarkerFile = $env:OUTSPIKE_SMOKE_MARKER_FILE
$smokeDir = $null
$stageDir = $null

Push-Location $repoRoot
try {
    # 1. Pre-flight verification (icon.ico magic bytes, rustup target, version)
    $icoPath = Join-Path $repoRoot "assets\icon.ico"
    if (-not (Test-Path -LiteralPath $icoPath)) {
        throw "Missing required Windows icon resource: $icoPath"
    }
    $icoBytes = [System.IO.File]::ReadAllBytes($icoPath)
    if ($icoBytes.Length -lt 22 -or $icoBytes[0] -ne 0 -or $icoBytes[1] -ne 0 -or $icoBytes[2] -ne 1 -or $icoBytes[3] -ne 0) {
        throw "Invalid ICO header in $icoPath (expected 00 00 01 00)"
    }

    if ($null -eq (Get-Command rustup -ErrorAction SilentlyContinue)) {
        throw "rustup was not found on PATH"
    }
    $installedTargets = (& rustup target list --installed)
    if ($LASTEXITCODE -ne 0) {
        throw "rustup target list --installed failed with exit code $LASTEXITCODE"
    }
    if (-not ($installedTargets -contains $Target)) {
        Write-Host "Installing Rust target $Target..."
        Invoke-Checked "rustup target add $Target" { rustup target add $Target }
    }

    $appVersion = Get-WorkspaceVersion -CargoTomlPath (Join-Path $repoRoot "Cargo.toml")
    Write-Host "Packaging Outspike v$appVersion for $Target..."

    # 2. Static CRT release build (WIN-BC-07: zero external VCRUNTIME140.dll dependency)
    if ([string]::IsNullOrWhiteSpace($origRustflags)) {
        $env:RUSTFLAGS = "-C target-feature=+crt-static"
    } else {
        $env:RUSTFLAGS = "$origRustflags -C target-feature=+crt-static"
    }
    Invoke-Checked "cargo build -p outspike -p outspike-cli --release --target $Target" {
        cargo build -p outspike -p outspike-cli --release --target $Target
    }

    $exePath = Join-Path $repoRoot "target\$Target\release\outspike.exe"
    $cliExePath = Join-Path $repoRoot "target\$Target\release\outspike-cli.exe"
    if (-not (Test-Path -LiteralPath $exePath)) {
        throw "Expected release executable was not produced: $exePath"
    }
    if (-not (Test-Path -LiteralPath $cliExePath)) {
        throw "Expected CLI release executable was not produced: $cliExePath"
    }
    $sizeMb = [Math]::Round((Get-Item -LiteralPath $exePath).Length / 1MB, 2)
    $cliSizeMb = [Math]::Round((Get-Item -LiteralPath $cliExePath).Length / 1MB, 2)
    Write-Host "Built $exePath ($sizeMb MB) and $cliExePath ($cliSizeMb MB)"

    # Optional static CRT import check when dumpbin.exe is available in the developer shell
    $dumpbin = Get-Command dumpbin.exe -ErrorAction SilentlyContinue
    if ($null -ne $dumpbin) {
        foreach ($binToCheck in @($exePath, $cliExePath)) {
            $imports = & $dumpbin.Source /nologo /dependents $binToCheck
            if ($LASTEXITCODE -eq 0) {
                $badDlls = $imports | Select-String -Pattern "VCRUNTIME140|MSVCP140" -SimpleMatch:$false
                if ($null -ne $badDlls) {
                    throw "Static CRT violation: $binToCheck unexpectedly depends on dynamic VC++ runtime DLLs:`n$badDlls"
                }
            }
        }
        Write-Host "Verified static CRT imports via dumpbin (zero VCRUNTIME140/MSVCP140 dependency)."
    }

    # 3. Deterministic first-frame GPU smoke check (WIN-BC-04)
    if (-not $SkipSmoke) {
        Write-Host "Running first-frame GPU smoke test (30s timeout)..."
        $smokeDir = Join-Path ([System.IO.Path]::GetTempPath()) ("outspike-smoke-" + [System.Guid]::NewGuid().ToString("N"))
        New-Item -ItemType Directory -Force -Path $smokeDir | Out-Null
        $markerFile = Join-Path $smokeDir "smoke.ok"

        $env:OUTSPIKE_SMOKE_TEST = "1"
        $env:OUTSPIKE_DISABLE_KEYCHAIN = "1"
        $env:OUTSPIKE_CONFIG_DIR = $smokeDir
        $env:OUTSPIKE_SMOKE_MARKER_FILE = $markerFile

        $proc = Start-Process -FilePath $exePath -PassThru
        # Required in Windows PowerShell 5.1 so ExitCode is populated after WaitForExit
        $null = $proc.Handle
        if (-not $proc.WaitForExit(30000)) {
            try { $proc.Kill() } catch {}
            throw "Outspike smoke test timed out after 30s"
        }
        if ($proc.ExitCode -ne 0) {
            throw "Outspike smoke test exited with non-zero code $($proc.ExitCode)"
        }
        if (-not (Test-Path -LiteralPath $markerFile)) {
            throw "Outspike smoke marker file was not created: $markerFile"
        }
        $markerText = Get-Content -LiteralPath $markerFile -Raw
        if ($markerText -notmatch "OUTSPIKE_SMOKE_OK") {
            throw "Unexpected smoke marker content: $markerText"
        }
        Write-Host "Smoke check passed: OUTSPIKE_SMOKE_OK (exit code 0)"
    } else {
        Write-Host "Skipping first-frame GPU smoke test (-SkipSmoke)."
    }

    # 4. Package portable ZIP from clean staging folder
    $distDir = Join-Path $repoRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    $stageDir = Join-Path ([System.IO.Path]::GetTempPath()) ("outspike-stage-" + [System.Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null

    Copy-Item -LiteralPath $exePath -Destination $stageDir
    Copy-Item -LiteralPath $cliExePath -Destination $stageDir
    foreach ($doc in @("LICENSE-MIT", "LICENSE-APACHE", "README.md")) {
        $docPath = Join-Path $repoRoot $doc
        if (Test-Path -LiteralPath $docPath) {
            Copy-Item -LiteralPath $docPath -Destination $stageDir
        }
    }

    $zipPath = Join-Path $distDir "Outspike-$Target.zip"
    Compress-Archive -Path (Join-Path $stageDir "*") -DestinationPath $zipPath -Force
    Write-Host "Packaged portable ZIP: $zipPath"
    Write-Sha256File -FilePath $zipPath

    # 5. Optional standard Windows Setup.exe installer via Inno Setup 6
    if ($BuildInstaller) {
        $isccPath = Find-IsccExecutable
        if ($null -eq $isccPath) {
            throw "Inno Setup compiler (ISCC.exe) was not found. Install Inno Setup 6 (e.g. 'choco install innosetup -y') and retry."
        }
        $issPath = Join-Path $repoRoot "scripts\windows\outspike.iss"
        if (-not (Test-Path -LiteralPath $issPath)) {
            throw "Inno Setup script not found: $issPath"
        }
        Write-Host "Building installer with $isccPath..."
        Invoke-Checked "ISCC.exe $issPath" {
            & $isccPath "/DMyAppVersion=$appVersion" "/DMyTarget=$Target" $issPath
        }
        $setupPath = Join-Path $distDir "Outspike-$Target-Setup.exe"
        if (-not (Test-Path -LiteralPath $setupPath)) {
            throw "Expected installer was not produced: $setupPath"
        }
        Write-Host "Packaged Setup installer: $setupPath"
        Write-Sha256File -FilePath $setupPath
    }
} finally {
    Pop-Location
    Restore-EnvVar -Name "RUSTFLAGS" -OriginalValue $origRustflags
    Restore-EnvVar -Name "OUTSPIKE_SMOKE_TEST" -OriginalValue $origSmokeTest
    Restore-EnvVar -Name "OUTSPIKE_CONFIG_DIR" -OriginalValue $origConfigDir
    Restore-EnvVar -Name "OUTSPIKE_SMOKE_MARKER_FILE" -OriginalValue $origMarkerFile
    if ($null -ne $smokeDir -and (Test-Path -LiteralPath $smokeDir)) {
        Remove-Item -Recurse -Force -LiteralPath $smokeDir -ErrorAction SilentlyContinue
    }
    if ($null -ne $stageDir -and (Test-Path -LiteralPath $stageDir)) {
        Remove-Item -Recurse -Force -LiteralPath $stageDir -ErrorAction SilentlyContinue
    }
}
