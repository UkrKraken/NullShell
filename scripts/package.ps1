# Assemble a standalone preview with only Windows as a runtime prerequisite.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\x86_64-pc-windows-msvc\release\nullshell.exe'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$dumpbin = & $vswhere -latest -products '*' -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' |
    Select-Object -First 1
if (-not $dumpbin) { throw 'MSVC dumpbin missing.' }
$imports = & $dumpbin /nologo /dependents $exe
if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect executable imports.' }
$dlls = @($imports | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '\.dll$' })
if (!$dlls.Count) { throw 'No DLL imports detected.' }
foreach ($dll in $dlls) {
    if ($dll -match '^(vcruntime|msvcp\d|msvcr\d|concrt|std-)' -or
        ($dll -notmatch '^(api|ext)-ms-' -and !(Test-Path -LiteralPath (Join-Path $env:SystemRoot "System32\$dll")))) {
        throw "External runtime dependency: $dll"
    }
}

$out = Join-Path $root 'dist\package'
$stage = Join-Path $root 'dist\stage'
$null = New-Item -ItemType Directory -Path $out, $stage -Force
Copy-Item -LiteralPath $exe -Destination (Join-Path $stage 'NullShell.exe')
foreach ($file in 'LICENSE','THIRD_PARTY_NOTICES.md','README.md','config/default.toml','docs/RECOVERY.md') {
    Copy-Item -LiteralPath (Join-Path $root $file) -Destination $stage
}
$dlls | Set-Content (Join-Path $stage 'windows-imports.txt') -Encoding ascii
$archive = Join-Path $out 'NullShell-windows-x64.zip'
Compress-Archive -Path "$stage\*" -DestinationPath $archive -Force
$hash = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  NullShell-windows-x64.zip" | Set-Content "$archive.sha256" -Encoding ascii
Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $root 'dist\unpacked') -Force
