#requires -Version 7.0
param(
    [Parameter(Mandatory)] [string] $Installer,
    [Parameter(Mandatory)] [string] $Version,
    [string] $PreviousInstaller,
    [string] $McpReceipt,
    [string] $PortableArchive,
    [switch] $RequireSignature
)

$ErrorActionPreference = 'Stop'
$Installer = (Resolve-Path -LiteralPath $Installer).Path
$installRoot = Join-Path $env:LOCALAPPDATA 'Programs\Sonjoo'
$shortcutPath = Join-Path ([Environment]::GetFolderPath('Programs')) 'Sonjoo.lnk'
$cli = Join-Path $installRoot 'sonjoo.exe'
$launcher = Join-Path $installRoot 'sonjoo-launcher.exe'

function Assert-Signature([string] $File) {
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.Status -ne 'Valid' -or -not $signature.TimeStamperCertificate) {
        throw "Expected a valid timestamped Authenticode signature for ${File}. Status is $($signature.Status)."
    }
}

function Invoke-Installer([string] $Action, [string] $Log, [string] $Package = $Installer) {
    $arguments = "$Action `"$Package`" /qn /norestart /l*v `"$Log`""
    $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $arguments -PassThru
    if (-not $process.WaitForExit(180000)) {
        $process.Kill()
        throw "Windows Installer timed out during $Action."
    }
    if ($process.ExitCode -ne 0) {
        if (Test-Path -LiteralPath $Log) {
            Get-Content -LiteralPath $Log -Tail 25 | Write-Host
        }
        throw "Windows Installer exited with $($process.ExitCode) during $Action."
    }
}

if ((Test-Path -LiteralPath $installRoot) -or (Test-Path -LiteralPath $shortcutPath)) {
    throw 'Run the installer smoke test on a fresh Windows account without Sonjoo installed.'
}
if ($RequireSignature) {
    Assert-Signature $Installer
}

$scratch = Join-Path ([IO.Path]::GetTempPath()) "sonjoo-msi-smoke-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory -Path $scratch
$data = Join-Path $scratch 'data'
$environment = @{}
foreach ($name in @('HOME', 'USERPROFILE', 'SONJOO_HOME', 'BROWSER', 'PATH')) {
    $environment[$name] = [Environment]::GetEnvironmentVariable($name)
}

$installed = $false
try {
    if ($PreviousInstaller) {
        if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64') {
            throw 'Windows ARM64 verification requires a native ARM64 host.'
        }
        Invoke-Installer '/i' (Join-Path $scratch 'previous.log') (Resolve-Path $PreviousInstaller).Path
        if (-not (Test-Path -LiteralPath $cli)) { throw 'Upgrade fixture installation failed.' }
    }
    Invoke-Installer '/i' (Join-Path $scratch 'install.log')
    $installed = $true
    foreach ($file in @($cli, $launcher, $shortcutPath, (Join-Path $installRoot 'Sonjoo Third-Party Notices.zip'))) {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
            throw "Installer did not create $file."
        }
    }

    if ($PreviousInstaller) {
        python "$PSScriptRoot/../../package_windows.py" verify-upgrade --target aarch64-pc-windows-msvc --previous 0.0.1 --version $Version
        if ($LASTEXITCODE -ne 0) { throw 'MSI upgrade verification failed.' }
    }
    $options = @()
    if ($McpReceipt) { $options += @('--mcp-receipt', $McpReceipt) }
    python "$PSScriptRoot/../../smoke_release.py" --installed-binary $cli --version $Version @options
    if ($LASTEXITCODE -ne 0) { throw 'Installed CLI verification failed.' }

    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcutPath)
    $target = if ($shortcut.TargetPath) { [IO.Path]::GetFullPath($shortcut.TargetPath) }
    # Windows Installer directory properties can include a trailing backslash.
    $workingDirectory = if ($shortcut.WorkingDirectory) {
        [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($shortcut.WorkingDirectory))
    }
    if ($target -ne [IO.Path]::GetFullPath($launcher) -or $shortcut.Arguments -or
        ($workingDirectory -and $workingDirectory -ne $installRoot)) {
        throw "Unexpected Start Menu shortcut. Target: '$($shortcut.TargetPath)', arguments: '$($shortcut.Arguments)', working directory: '$($shortcut.WorkingDirectory)'. Expected '$launcher'."
    }

    if ($RequireSignature) {
        Assert-Signature $cli
        Assert-Signature $launcher
    }
    if ($PortableArchive) {
        $zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $PortableArchive).Path)
        $portableCli = Join-Path $scratch 'portable-sonjoo.exe'
        try {
            $entries = @($zip.Entries | Where-Object FullName -CEQ 'sonjoo.exe')
            if ($entries.Count -ne 1) {
                throw 'Expected exactly one sonjoo.exe in the portable archive.'
            }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0], $portableCli)
        } finally {
            $zip.Dispose()
        }
        if ($RequireSignature) {
            Assert-Signature $portableCli
        }
        if ((Get-FileHash -LiteralPath $portableCli).Hash -ne (Get-FileHash -LiteralPath $cli).Hash) {
            throw 'The installed command and portable archive contain different executables.'
        }
    }

    $env:HOME = $scratch
    $env:USERPROFILE = $scratch
    $env:SONJOO_HOME = $data
    $env:BROWSER = 'none'
    $env:PATH = "$env:SystemRoot\System32"
    if (Get-Command -Name rustc, cargo -ErrorAction SilentlyContinue) {
        throw 'The smoke test PATH must exclude Rust and Cargo.'
    }
    $reportedVersion = & $cli --version
    if ($LASTEXITCODE -ne 0 -or $reportedVersion -cne "sonjoo $Version") {
        throw "The installed CLI did not report Sonjoo $Version."
    }

    $process = Start-Process -FilePath $target -WorkingDirectory $installRoot -PassThru
    if (-not $process.WaitForExit(30000)) {
        $process.Kill()
        throw 'The Sonjoo launcher did not exit after starting the dashboard.'
    }
    if ($process.ExitCode -ne 0) {
        throw "The Sonjoo launcher exited with $($process.ExitCode)."
    }
    $connection = Get-Content -LiteralPath (Join-Path $data 'desktop.json') -Raw | ConvertFrom-Json
    $url = "http://127.0.0.1:$($connection.port)"
    $page = Invoke-WebRequest -Uri $url -NoProxy -TimeoutSec 5
    $info = Invoke-RestMethod -Uri "$url/api/info" -NoProxy -TimeoutSec 5 -Headers @{
        'X-Sonjoo-Token' = $connection.token
    }
    if ($page.Headers['Content-Type'] -notmatch '^text/html\b' -or
        $page.Content -notmatch '<title>[^<]*\bSonjoo</title>' -or
        $page.Content -notmatch 'src="/workbench/app\.js"' -or
        $info.name -cne 'Sonjoo' -or $info.version -cne $Version) {
        throw 'The launcher did not serve the installed Sonjoo dashboard.'
    }
    $script = Invoke-WebRequest -Uri "$url/workbench/app.js" -NoProxy -TimeoutSec 5
    if ($script.Headers['Content-Type'] -notmatch '^text/javascript\b' -or -not $script.Content.Length) {
        throw 'The installed dashboard JavaScript was not available.'
    }
    & $cli desktop stop
    if ($LASTEXITCODE -ne 0 -or (Test-Path -LiteralPath (Join-Path $data 'desktop.json'))) {
        throw 'The installed Sonjoo dashboard did not stop.'
    }
} finally {
    try {
        if ((Test-Path -LiteralPath (Join-Path $data 'desktop.json')) -and (Test-Path -LiteralPath $cli)) {
            & $cli desktop stop
        }
        foreach ($name in $environment.Keys) {
            [Environment]::SetEnvironmentVariable($name, $environment[$name])
        }
        if ($installed) {
            Invoke-Installer '/x' (Join-Path $scratch 'uninstall.log')
        }
    } finally {
        Remove-Item -LiteralPath $scratch -Recurse -Force
    }
}
if ((Test-Path -LiteralPath $installRoot) -or (Test-Path -LiteralPath $shortcutPath)) {
    throw 'The Sonjoo installer did not remove the application and Start Menu shortcut.'
}
Write-Host 'Verified per-user MSI install, Start Menu launcher, dashboard and uninstall.'
