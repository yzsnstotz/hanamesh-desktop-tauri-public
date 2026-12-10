import assert from 'node:assert/strict'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import path from 'node:path'

const windowsPowerShell = '\\WindowsPowerShell\\v1.0\\powershell.exe'
const normalShell = '$SYSDIR' + windowsPowerShell
const nativeShell = '$WINDIR\\Sysnative' + windowsPowerShell
const invocation = shell => 'nsExec::ExecToStack `' + `"${shell}" -NoProfile -NonInteractive -Command "` + '${DSH_PROCESS_COMMAND}"`'

export function windowsInstallerTemplate(source, privacyPage) {
  const lines = source.split(/\r?\n/)
  const definitions = lines.filter(line => line.startsWith('  !define DSH_PROCESS_COMMAND '))
  assert.equal(definitions.length, 1, 'expected one upstream installer process command')
  const command = definitions[0]
  const rewrites = [
    ['Get-CimInstance Win32_Process | Where-Object { $$file=$$_.ExecutablePath;', 'Get-Process | Where-Object { $$file=$$_.Path;'],
    ["'.exe')) }); if ($$env:DSH_INSTALL_STOP", "'.exe')) } | Select-Object Id,StartTime); if ($$env:DSH_INSTALL_STOP"],
    ['$$target.ProcessId', '$$target.Id'],
    ['$$target.CreationDate', '$$target.StartTime'],
    ['& $$env:SystemRoot\\System32\\taskkill.exe /PID $$process.Id /F >$$null 2>&1;', '$$process.Kill();'],
  ]
  let replacement = command
  for (const [oldText, newText] of rewrites) {
    assert.equal(command.split(oldText).length - 1, 1, `upstream installer process check changed: ${oldText}`)
    replacement = replacement.replace(oldText, newText)
  }

  const privacyAnchor = '; 2. License Page (if defined)'
  assert.equal(lines.filter(line => line === privacyAnchor).length, 1, 'expected upstream license page anchor')
  const normalCall = invocation(normalShell)
  assert.equal(lines.filter(line => line.trim() === normalCall).length, 2, 'expected native process query and stop calls')
  return lines.map(line => {
    if (line === privacyAnchor) return 'Page custom HanaMeshPrivacyPage\n' + line
    if (line === command) return replacement
    if (line.trim() !== normalCall) return line
    const indent = line.slice(0, line.indexOf(normalCall))
    return [
      '${If} ${FileExists} ' + `"${nativeShell}"`,
      `  ${invocation(nativeShell)}`,
      '${Else}',
      `  ${normalCall}`,
      '${EndIf}',
    ].map(entry => indent + entry).join('\n')
  }).join('\n') + '\n' + privacyPage
}

export function writeWindowsInstallerConfig(tauriRoot) {
  const templates = path.join(tauriRoot, 'templates')
  const output = path.join(tauriRoot, 'target', 'hanamesh-packaging')
  mkdirSync(output, { recursive: true })
  const template = path.join(output, 'installer.nsi')
  const source = readFileSync(path.join(templates, 'installer.nsi'), 'utf8')
  const privacyPage = readFileSync(new URL('./privacy-page.nsh', import.meta.url), 'utf8')
  writeFileSync(template, windowsInstallerTemplate(source, privacyPage))
  const config = path.join(output, 'windows.json')
  writeFileSync(config, JSON.stringify({ bundle: { windows: { nsis: { template } } } }))
  return config
}
