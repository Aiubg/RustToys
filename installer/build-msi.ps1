using namespace Microsoft.Deployment.WindowsInstaller

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$WixBin,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [string]$Executable = 'target/release/RustToys.exe',
    [string]$Output = "dist/RustToys-v$Version-x64.msi"
)

$ErrorActionPreference = 'Stop'
$WixBin = (Resolve-Path -LiteralPath $WixBin).Path
$Executable = (Resolve-Path -LiteralPath $Executable).Path
$work = (New-Item -ItemType Directory -Force "target/msi/$Version").FullName
$Output = [IO.Path]::GetFullPath($Output)
New-Item -ItemType Directory -Force (Split-Path $Output) | Out-Null
$code = [guid]::NewGuid().ToString('B').ToUpperInvariant()

# Generate the license dialog from the same license shipped with the application.
$license = (Get-Content LICENSE -Raw).Replace('\', '\\').Replace('{', '\{').Replace('}', '\}')
$license = $license -replace '\r?\n', '\par '
Set-Content "$work/License.rtf" ('{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs18 ' + $license + '}') -Encoding ascii

& "$WixBin/candle.exe" -nologo -arch x64 "-dVersion=$Version" "-dProductCode=$code" `
    "-dExecutable=$Executable" "-dLicense=$work/License.rtf" -out "$work/main.wixobj" wix/main.wxs
if ($LASTEXITCODE) { throw 'WiX compilation failed' }

foreach ($culture in 'en-us', 'zh-cn') {
    & "$WixBin/light.exe" -nologo -ext WixUIExtension "-cultures:$culture" -loc "wix/$culture.wxl" `
        -out "$work/$culture.msi" "$work/main.wixobj"
    if ($LASTEXITCODE) { throw "WiX link failed for $culture" }
}

# The two databases must share their ProductCode and code page. Windows Installer
# selects the embedded decimal LCID transform, with English as the base language.
Add-Type -Path "$WixBin/Microsoft.Deployment.WindowsInstaller.dll"
$mst = "$work/2052.mst"
$base = [Database]::new("$work/en-us.msi", [DatabaseOpenMode]::Transact)
$zh = [Database]::new("$work/zh-cn.msi", [DatabaseOpenMode]::ReadOnly)
try {
    if (!$zh.GenerateTransform($base, $mst)) { throw 'Empty Chinese transform' }
    $zh.CreateTransformSummaryInfo($base, $mst, 0, 0)
    $record = [Record]::new(1)
    try {
        $record.SetStream(1, $mst)
        $base.Execute("INSERT INTO ``_Storages`` (``Name``, ``Data``) VALUES ('2052', ?)", $record)
    } finally { $record.Dispose() }
    $summary = $base.SummaryInfo
    try {
        $summary.Template = 'x64;1033,2052'
        $summary.Persist()
    } finally { $summary.Dispose() }
    $base.Commit()
} finally {
    $zh.Dispose()
    $base.Dispose()
}
# Validate the embedded language and both dialog variants without installing.
$check = [Database]::new("$work/en-us.msi", [DatabaseOpenMode]::Transact)
try {
    if ($check.ExecuteScalar("SELECT Name FROM _Storages WHERE Name='2052'") -ne '2052') {
        throw 'Missing embedded Chinese language transform'
    }
    foreach ($lcid in '1033', '2052') {
        if ($lcid -eq '2052') { $check.ApplyTransform($mst) }
        if ($check.ExecuteScalar("SELECT Value FROM Property WHERE Property='ProductLanguage'") -ne $lcid) {
            throw "Incorrect installer language: $lcid"
        }
        foreach ($id in 'DESKTOPSHORTCUT', 'STARTMENUSHORTCUT') {
            if ($check.ExecuteStringQuery("SELECT Value FROM Property WHERE Property='$id'").Count -ne 0 -or
                !$check.ExecuteScalar("SELECT Text FROM Control WHERE Dialog_='ShortcutDlg' AND Property='$id'")) {
                throw "Missing or preselected shortcut: $id"
            }
        }
    }
} finally { $check.Dispose() }
Copy-Item "$work/en-us.msi" $Output -Force
