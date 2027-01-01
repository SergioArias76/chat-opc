# Publica una nueva version firmada de OPC.
#
# Pasos:
#   1. Sube "version" en Cargo.toml (por ejemplo 0.2.1 -> 0.2.2)
#   2. Ejecuta:  .\publicar.ps1
#
# Compila, firma con tu clave privada, copia la app a %USERPROFILE%\ChatOPC
# y la abre. Mientras la tengas abierta, tus companeros veran el boton
# "Actualizar ahora" y la nueva version se ira contagiando de PC en PC.

$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
Set-Location $PSScriptRoot

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Write-Host "== Publicando OPC v$version ==" -ForegroundColor Cyan

if (-not (Test-Path .\formularios\planillas.rs)) {
    Write-Host "Faltan las planillas oficiales (carpeta formularios\). No se publica una version sin formularios." -ForegroundColor Red
    exit 1
}

cargo build --release
if ($LASTEXITCODE -ne 0) { Write-Host "Fallo la compilacion" -ForegroundColor Red; exit 1 }

& .\target\release\opc-firmar.exe firmar .\target\release\chat-opc.exe
if ($LASTEXITCODE -ne 0) { Write-Host "Fallo la firma" -ForegroundColor Red; exit 1 }

$dist = Join-Path $env:USERPROFILE "ChatOPC"
New-Item -ItemType Directory -Force $dist | Out-Null
$exe = Join-Path $dist "chat-opc.exe"

# Cierra tu copia publicada anterior (solo la de esta carpeta) para reemplazarla.
Get-Process chat-opc -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force
Start-Sleep -Milliseconds 500

Copy-Item .\target\release\chat-opc.exe $exe -Force
Copy-Item .\target\release\chat-opc.sig (Join-Path $dist "chat-opc.sig") -Force
Start-Process $exe

Write-Host "Listo: v$version publicada y abierta desde $dist" -ForegroundColor Green
