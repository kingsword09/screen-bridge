param(
  [Parameter(Mandatory = $true)][string]$ApplicationPath,
  [Parameter(Mandatory = $true)][string]$InstallerPath
)

$ErrorActionPreference = 'Stop'

function Get-PeArchitecture([string]$Path) {
  $stream = [System.IO.File]::OpenRead($Path)
  $reader = $null
  try {
    $reader = [System.IO.BinaryReader]::new($stream)
    if ($reader.ReadUInt16() -ne 0x5A4D) { return 'invalid' }
    $stream.Position = 0x3C
    $peOffset = $reader.ReadInt32()
    if ($peOffset -lt 0 -or $peOffset + 6 -gt $stream.Length) { return 'invalid' }
    $stream.Position = $peOffset
    if ($reader.ReadUInt32() -ne 0x00004550) { return 'invalid' }
    $machine = $reader.ReadUInt16()
    switch ($machine) {
      0x8664 { return 'x64' }
      0xAA64 { return 'arm64' }
      0x014c { return 'x86' }
      default { return 'unknown' }
    }
  } finally {
    if ($reader) { $reader.Dispose() } else { $stream.Dispose() }
  }
}

function Get-CertificateSha256($Certificate) {
  if (-not $Certificate) { return $null }
  $algorithm = [System.Security.Cryptography.SHA256]::Create()
  try {
    $bytes = $algorithm.ComputeHash($Certificate.RawData)
    return ([System.BitConverter]::ToString($bytes)).Replace('-', '').ToLowerInvariant()
  } finally {
    $algorithm.Dispose()
  }
}

function Get-Artifact([string]$Path, [string]$ExpectedName, [string]$ExpectedArchitecture) {
  if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw 'artifact_missing' }
  $item = Get-Item -LiteralPath $Path
  $version = $item.VersionInfo
  $signature = Get-AuthenticodeSignature -FilePath $item.FullName
  $signatureStatus = switch ($signature.Status.ToString()) {
    'Valid' { 'signed_valid' }
    'NotSigned' { 'unsigned' }
    default { 'signed_invalid' }
  }
  return [ordered]@{
    file_name = $item.Name
    expected_name = $ExpectedName
    architecture = Get-PeArchitecture $item.FullName
    expected_architecture = $ExpectedArchitecture
    sha256 = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    signature_status = $signatureStatus
    signer_sha256 = if ($signatureStatus -eq 'signed_valid') { Get-CertificateSha256 $signature.SignerCertificate } else { $null }
    product_name = [string]$version.ProductName
    file_description = [string]$version.FileDescription
    file_version = [string]$version.FileVersion
    product_version = [string]$version.ProductVersion
    original_filename = [string]$version.OriginalFilename
  }
}

try {
  $application = Get-Artifact $ApplicationPath 'screenbridge.exe' 'x64'
  $installer = Get-Artifact $InstallerPath 'screenbridge-windows-x64-setup.exe' 'x86'
  $report = [ordered]@{
    schema = 'screenbridge.windows-artifact-metadata'
    schema_version = 1
    scope = 'windows_pe_and_version_resource_metadata_only'
    application = $application
    installer = $installer
  }
  $report | ConvertTo-Json -Depth 6 -Compress
} catch {
  [ordered]@{
    schema = 'screenbridge.windows-artifact-metadata'
    schema_version = 1
    scope = 'windows_pe_and_version_resource_metadata_only'
    error = 'required_windows_artifact_metadata_unreadable'
  } | ConvertTo-Json -Compress
  exit 2
}
