param(
    [Parameter(Mandatory = $true)][string]$Setup,
    [Parameter(Mandatory = $true)][string]$InstalledDirectory,
    [ValidateSet('NotSigned', 'Valid')][string]$ExpectedSignature = 'NotSigned',
    [string]$Version
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Checks 3 C5 and 8 C20 require Windows.' }
if (-not $Version) {
    $Version = (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'tauri.hanamesh.conf.json') | ConvertFrom-Json).version
}

Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies ([System.Drawing.Icon].Assembly.Location) -TypeDefinition @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;

public static class InstallerIcons {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    static extern uint ExtractIconEx(string file, int index, out IntPtr large, out IntPtr small, uint count);

    [DllImport("user32.dll")]
    static extern bool DestroyIcon(IntPtr icon);

    static string Fingerprint(IntPtr handle) {
        using (var icon = Icon.FromHandle(handle))
        using (var bitmap = icon.ToBitmap())
        using (var bytes = new MemoryStream())
        using (var hash = SHA256.Create()) {
            bitmap.Save(bytes, ImageFormat.Png);
            bytes.Position = 0;
            return Convert.ToBase64String(hash.ComputeHash(bytes));
        }
    }

    public static string[] Read(string file) {
        IntPtr large;
        IntPtr small;
        uint count = ExtractIconEx(file, 0, out large, out small, 1);
        try {
            if (count != 1 || large == IntPtr.Zero || small == IntPtr.Zero)
                throw new InvalidDataException("Missing primary large or small icon in " + file);
            return new [] { Fingerprint(large), Fingerprint(small) };
        } finally {
            if (large != IntPtr.Zero) DestroyIcon(large);
            if (small != IntPtr.Zero) DestroyIcon(small);
        }
    }
}
'@

$setupPath = (Get-Item -LiteralPath $Setup).FullName
$main = Join-Path $InstalledDirectory 'deepseek-harness-desktop.exe'
$uninstaller = Join-Path $InstalledDirectory 'uninstall.exe'
$notification = Join-Path $InstalledDirectory 'icons\hanamesh.png'
$ico = (Get-Item -LiteralPath (Join-Path $PSScriptRoot 'icon.ico')).FullName
$expectedIcons = [InstallerIcons]::Read($ico)
foreach ($file in @($setupPath, $main, $uninstaller)) {
    $target = (Get-Item -LiteralPath $file).FullName
    $icons = [InstallerIcons]::Read($target)
    if ($icons[0] -cne $expectedIcons[0] -or $icons[1] -cne $expectedIcons[1]) {
        throw "Check 3 C5: primary large or small icon differs from icon.ico in $target"
    }
}
$expectedPng = (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot '32x32.png')).Hash
if ((Get-FileHash -LiteralPath $notification).Hash -cne $expectedPng) {
    throw 'Check 3 C5: the installed notification PNG differs from packaging/32x32.png'
}

$mainVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo((Get-Item -LiteralPath $main).FullName)
$installedVersion = '{0}.{1}.{2}' -f $mainVersion.FileMajorPart, $mainVersion.FileMinorPart, $mainVersion.FileBuildPart
if ($installedVersion -cne $Version) { throw "Check 1 C3: expected Windows file version $Version, got $installedVersion" }

$signatures = [ordered]@{}
foreach ($file in @($setupPath, $main)) {
    $status = (Get-AuthenticodeSignature -LiteralPath $file).Status.ToString()
    if ($status -cne $ExpectedSignature) {
        throw "Check 8 C20: expected $ExpectedSignature for $file, got $status"
    }
    $signatures[[IO.Path]::GetFileName($file)] = $status
}
[ordered]@{
    '1 C3' = $installedVersion
    '3 C5' = 'PASS: setup, installed app, uninstaller, notification'
    '8 C20' = $signatures
} | ConvertTo-Json -Depth 3
