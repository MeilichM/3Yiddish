# Populated by the site build. Keep caller preferences local to this script block.
& {
  $ErrorActionPreference = 'Stop'
  $cpu = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
  $arch = switch ($cpu) {
    'AMD64' { 'x86_64' }
    'ARM64' { 'aarch64' }
    default { throw "Unsupported Windows CPU: $cpu" }
  }
  $name = "3yiddish-app-windows-$arch.msi"
  $assets = @{
    # RELEASE_ASSETS
  }
  $asset = $assets[$name]
  if (!$asset) { throw "No approved Windows package for $arch yet." }
  $dir = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
  New-Item -ItemType Directory -Path $dir | Out-Null
  try {
    $file = Join-Path $dir $name
    $url = "https://github.com/TripleU613/3Yiddish/releases/download/$($asset.tag)/$name"
    Invoke-WebRequest -Uri $url -OutFile $file -UseBasicParsing
    if ((Get-Item -LiteralPath $file).Length -ne $asset.size -or
        (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $asset.hash) {
      throw 'Package verification failed. Installation cancelled.'
    }
    if ((Get-AuthenticodeSignature -FilePath $file).Status -ne 'Valid') { throw 'Invalid MSI signature.' }
    $exe = Join-Path $env:SystemRoot 'System32\msiexec.exe'
    $run = Start-Process -FilePath $exe -ArgumentList @('/i', ('"' + $file + '"')) -Wait -PassThru
    if ($run.ExitCode -notin @(0, 3010)) { throw "Installer exited with $($run.ExitCode)." }
    if ($run.ExitCode -eq 3010) { Write-Host 'Restart Windows to complete installation.' }
  } finally {
    Remove-Item -LiteralPath $dir -Recurse -Force
  }
}
