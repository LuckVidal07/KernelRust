# Inicia o Fusao no QEMU para Windows. Uso: powershell -ExecutionPolicy Bypass -File iniciar-vm.ps1
$ErrorActionPreference = "Stop"
$qemu = "C:\Program Files\qemu"
$exe = Join-Path $qemu "qemu-system-x86_64.exe"
$firmware = Join-Path $qemu "share\edk2-x86_64-code.fd"
$disco = Join-Path $PSScriptRoot "dist\fusao.img"
foreach ($f in $exe, $firmware, $disco) {
    if (-not (Test-Path $f)) { throw "Arquivo ausente: $f" }
}
Push-Location (Split-Path $disco)
try {
    & $exe -machine q35 -cpu max -smp 4 -m 512 -net none -vga virtio `
        -audiodev dsound,id=som -device ich9-intel-hda -device hda-output,audiodev=som `
        -netdev user,id=rede -device rtl8139,netdev=rede `
        -drive "if=pflash,format=raw,readonly=on,file=$firmware" `
        -drive "format=raw,file=fusao.img"
} finally { Pop-Location }
