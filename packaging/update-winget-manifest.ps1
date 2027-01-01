param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$Sha256
)

$ErrorActionPreference = 'Stop'
$v = $Version.TrimStart('v')
$sha = $Sha256.ToUpperInvariant()
$dir = Join-Path (Split-Path -Parent $MyInvocation.MyCommand.Path) 'winget'

foreach ($file in Get-ChildItem -Path $dir -Filter 'Reworld.LumeView*.yaml') {
    $text = Get-Content -Path $file.FullName -Raw -Encoding UTF8
    $text = $text -replace '(?m)^PackageVersion:\s*.+$', "PackageVersion: $v"
    $text = $text -replace '/releases/download/v[^/]+/', "/releases/download/v$v/"
    $text = $text -replace '(?m)^(\s*InstallerSha256:\s*).+$', "`${1}$sha"
    Set-Content -Path $file.FullName -Value $text -NoNewline -Encoding UTF8
}

Write-Host "Updated WinGet manifests in $dir to v$v (SHA-256: $sha)"
winget validate --manifest $dir
