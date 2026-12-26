import { type KeyboardEvent, type ReactNode, useEffect, useState } from 'react'
import { Box, Check, Keyboard, Layers2, Sparkles } from 'lucide-react'
import { type Bootstrap, type Settings, call, defaults, describe, formatBytes, shortcutLabel } from './api'
import { Mark, useAppearance } from './shelf'

const tabs = [
  { id: 'general', label: 'General', icon: Keyboard },
  { id: 'appearance', label: 'Appearance', icon: Sparkles },
  { id: 'shelves', label: 'Shelves', icon: Layers2 },
  { id: 'storage', label: 'Storage', icon: Box },
] as const
type Tab = typeof tabs[number]['id']

function Row({ label, detail, children }: { label: string; detail?: string; children: ReactNode }) {
  return <div className="setting-row"><div className="setting-description"><strong>{label}</strong>{detail && <p>{detail}</p>}</div>{children}</div>
}
function Toggle({ label, value, set }: { label: string; value: boolean; set: (value: boolean) => void }) {
  return <button type="button" role="switch" aria-label={label} aria-checked={value} className="switch" onClick={() => set(!value)}><span /></button>
}
function Segment<T extends string>({ label, value, choices, set }: { label: string; value: T; choices: readonly [T, string][]; set: (value: T) => void }) {
  return <div className="segment" role="group" aria-label={label}>
    {choices.map(([key, title]) => <button key={key} type="button" aria-pressed={key === value} onClick={() => set(key)}>{title}</button>)}
  </div>
}

export function SettingsWindow() {
  const [tab, setTab] = useState<Tab>('general')
  const [form, setForm] = useState<Settings>(defaults)
  const [saved, setSaved] = useState<Settings | null>(null)
  const [platform, setPlatform] = useState('')
  const [shortcutError, setShortcutError] = useState(false)
  const [recording, setRecording] = useState(false)
  const [bytes, setBytes] = useState<number | null>(null)
  const [status, setStatus] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  useAppearance(form)
  const dirty = JSON.stringify(saved) !== JSON.stringify(form)
  useEffect(() => {
    void Promise.all([call<Settings>('get_settings'), call<Bootstrap>('bootstrap')]).then(([settings, state]) => {
      setForm(settings)
      setSaved(settings)
      setPlatform(state.platform)
      setShortcutError(state.shortcutUnavailable)
    }).catch(error => setError(describe(error)))
    void call<number>('storage').then(setBytes).catch(error => setError(describe(error)))
  }, [])
  function update<K extends keyof Settings>(key: K, value: Settings[K]) {
    setForm(previous => ({ ...previous, [key]: value }))
    setStatus('')
    setError('')
  }
  const record = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (!recording) return
    event.preventDefault()
    if (event.key === 'Escape') { setRecording(false); return }
    if (['Shift', 'Alt', 'Control', 'Meta'].includes(event.key)) return
    const modifiers = [
      event.metaKey && (platform === 'macos' ? 'Command' : 'Super'),
      event.ctrlKey && 'Control', event.altKey && 'Alt', event.shiftKey && 'Shift',
    ].filter(Boolean)
    const key = /^Key[A-Z]$/.test(event.code) ? event.code.slice(3)
      : /^Digit[0-9]$/.test(event.code) ? event.code.slice(5)
      : /^(Space|Tab|Enter|Backspace|Delete|Home|End|PageUp|PageDown|Arrow(Up|Down|Left|Right)|F([1-9]|1[0-9]|2[0-4]))$/.test(event.code) ? event.code : ''
    if (!key || !modifiers.length) { setError('Choose a supported key with at least one modifier.'); return }
    update('shortcut', [...modifiers, key].join('+'))
    setRecording(false)
  }
  const save = async () => {
    setBusy(true)
    setError('')
    try {
      await call('save_settings', { settings: form })
      setSaved(form)
      setShortcutError(false)
      setStatus('Settings saved')
    } catch (error) {
      setStatus('')
      setError(describe(error))
    } finally { setBusy(false) }
  }
  const reclaim = async () => {
    setBusy(true)
    try {
      const count = await call<number>('reclaim_storage')
      setBytes(await call<number>('storage'))
      setError('')
      setStatus(count ? `Cleared ${count} unused ${count === 1 ? 'file' : 'files'}` : 'No unused files to clear')
    } catch (error) { setError(describe(error)) } finally { setBusy(false) }
  }
  return <main className="settings-window">
    <nav className="settings-nav" aria-label="Settings categories">
      <div className="settings-brand"><Mark size={33} /><strong>Dropzone</strong></div>
      {tabs.map(({ id, label, icon: Icon }) => <button key={id} type="button" aria-current={id === tab ? 'page' : undefined} onClick={() => setTab(id)}><Icon size={17} /> {label}</button>)}
      <span className="settings-version">Version 0.1.0</span>
    </nav>
    <div className="settings-main">
      <div className="settings-content">
        <h1>{tabs.find(item => item.id === tab)?.label}</h1>
        <fieldset disabled={!saved || busy}>
          {tab === 'general' && <>
            <Row label="Show shelf shortcut" detail="Use this shortcut from anywhere.">
              <button type="button" aria-label="Record global shortcut" className="shortcut-button" onClick={() => setRecording(true)} onKeyDown={record} onBlur={() => setRecording(false)}>
                <Keyboard size={14} /> {recording ? 'Press keys…' : shortcutLabel(form.shortcut, platform)}
              </button>
            </Row>
            {shortcutError && <p className="error-text">The saved shortcut could not be registered. Record a different one.</p>}
            <Row label="Launch at startup" detail="Keep Dropzone ready when you sign in."><Toggle label="Launch at startup" value={form.startup} set={value => update('startup', value)} /></Row>
            {!form.dockOnEdge && <Row label="Edge drop target" detail="Show a small drop target on the desktop."><Toggle label="Edge drop target" value={form.edgeTarget} set={value => update('edgeTarget', value)} /></Row>}
            {platform === 'macos' && <Row label="Shake to show shelf" detail="Move a dragged file quickly from side to side."><Toggle label="Shake to show shelf" value={form.shake} set={value => update('shake', value)} /></Row>}
          </>}
          {tab === 'appearance' && <>
            <Row label="Color mode"><Segment label="Color mode" value={form.appearance} choices={[[ 'system', 'System'], ['light', 'Light'], ['dark', 'Dark']]} set={value => update('appearance', value)} /></Row>
            <Row label="Translucent shelves" detail="Use desktop blur where supported."><Toggle label="Translucent shelves" value={form.transparency} set={value => update('transparency', value)} /></Row>
            <Row label="Animations" detail="Animate shelf and drop feedback."><Toggle label="Animations" value={form.animate} set={value => update('animate', value)} /></Row>
          </>}
          {tab === 'shelves' && <>
            <Row label="Width"><div className="width-control"><input aria-label="Shelf width" type="range" min={300} max={520} step={10} value={form.width} onChange={event => update('width', Number(event.target.value))} /><output>{form.width} px</output></div></Row>
            <Row label="Dock to screen edge" detail="Hover the tab to reveal the shelf."><Toggle label="Dock to screen edge" value={form.dockOnEdge} set={value => update('dockOnEdge', value)} /></Row>
            {form.dockOnEdge
              ? <Row label="Dock side"><Segment label="Dock side" value={form.position === 'left' ? 'left' : 'right'} choices={[[ 'left', 'Left'], ['right', 'Right']]} set={value => update('position', value)} /></Row>
              : <Row label="Starting position" detail="Applies to new shelves."><Segment label="Starting position" value={form.position} choices={[[ 'left', 'Left'], ['center', 'Center'], ['right', 'Right']]} set={value => update('position', value)} /></Row>}
            {!form.dockOnEdge && <Row label="Always on top"><Toggle label="Always on top" value={form.alwaysOnTop} set={value => update('alwaysOnTop', value)} /></Row>}
            <Row label="Hide when empty" detail="Hide a shelf when its last item is removed."><Toggle label="Hide when empty" value={form.hideEmpty} set={value => update('hideEmpty', value)} /></Row>
          </>}
          {tab === 'storage' && <>
            <Row label="Stored copies" detail="Clipboard images and exported snippets."><span className="storage-total">{bytes === null ? '…' : formatBytes(bytes)}</span></Row>
            <Row label="Clear unused copies" detail="Free space used by copies of removed items."><button className="secondary" type="button" onClick={() => { void reclaim() }}>Clear copies</button></Row>
            <Row label="Expire shelf entries" detail="Applied when Dropzone launches. Original files stay in place.">
              <select aria-label="Expire shelf entries" value={form.cleanupDays} onChange={event => update('cleanupDays', Number(event.target.value))}>
                <option value={0}>Never</option><option value={7}>After 7 days</option><option value={30}>After 30 days</option><option value={90}>After 90 days</option>
              </select>
            </Row>
          </>}
        </fieldset>
      </div>
      <footer className="settings-footer">
        <div className="settings-feedback" aria-live="polite">{error ? <span className="error-text">{error}</span> : status ? <span><Check size={14} /> {status}</span> : null}</div>
        <div className="settings-buttons"><button className="secondary" disabled={!saved || busy} onClick={() => { setForm(defaults); setStatus(''); setError('') }}>Restore defaults</button>
          <button className="primary" disabled={!saved || (!dirty && !shortcutError) || busy} onClick={() => { void save() }}>Save changes</button></div>
      </footer>
    </div>
  </main>
}
