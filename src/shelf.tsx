import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react'
import { Menu, MenuItem, PredefinedMenuItem } from '@tauri-apps/api/menu'
import { AnimatePresence, MotionConfig, motion, useReducedMotion } from 'motion/react'
import {
  ArrowDownToLine, ArrowUpRight, Check, ChevronDown, ChevronUp, Clipboard, Ellipsis,
  ExternalLink, Eye, File, FileText, Folder, GripHorizontal, Image, Link2, Plus, Settings2,
  Share, X,
} from 'lucide-react'
import { type Bootstrap, type Item, call, defaults, describe, formatBytes, shortcutLabel, useEvent } from './api'
import { allowDrop, receiveDrop } from './drop'

const springs = { type: 'spring' as const, stiffness: 430, damping: 32 }
export function Mark({ size = 25 }: { size?: number }) {
  return <span className="mark" style={{ width: size, height: size }}><ArrowDownToLine size={size * .58} strokeWidth={2.15} /></span>
}
function IconButton({ title, children, action }: { title: string; children: ReactNode; action: () => void }) {
  return <button type="button" className="icon-button" title={title} aria-label={title} onClick={action}>{children}</button>
}
export function useAppearance(settings: typeof defaults) {
  useEffect(() => {
    document.documentElement.dataset.theme = settings.appearance
    document.documentElement.dataset.glass = String(settings.transparency)
  }, [settings.appearance, settings.transparency])
}
function kindLabel(item: Item) {
  if (item.kind === 'url') return 'Link'
  if (item.kind === 'text') return 'Text'
  if (item.kind === 'folder') return 'Folder'
  const parts = item.title.split('.')
  const ext = parts.length > 1 ? parts.at(-1)?.toUpperCase() : ''
  return ext || (item.kind === 'image' ? 'Image' : 'File')
}
function Thumbnail({ item, large = false }: { item: Item; large?: boolean }) {
  const [image, setImage] = useState<string | null>(null)
  useEffect(() => {
    let alive = true
    if (item.kind === 'image' && !item.missing) {
      void call<string | null>('thumbnail', { id: item.id, large }).then(src => {
        if (alive) setImage(src)
      }).catch(() => { if (alive) setImage(null) })
    }
    return () => { alive = false }
  }, [item.id, item.kind, item.missing, item.bytes, large])
  const Icon = { folder: Folder, text: FileText, file: File, url: Link2, image: Image }[item.kind]
  return <span className={`thumb thumb-${item.kind} ${large ? 'thumb-large' : ''}`}>
    {image && !item.missing ? <img src={image} alt={large ? item.title : ''} draggable={false} /> : <Icon size={large ? 42 : 19} strokeWidth={1.6} />}
  </span>
}
type MenuOption = { text: string; action: () => void; enabled?: boolean } | 'separator'
let previousMenu: { menu: Menu; items: (MenuItem | PredefinedMenuItem)[] } | undefined
async function nativeMenu(options: MenuOption[]) {
  if (previousMenu) {
    await previousMenu.menu.close()
    await Promise.all(previousMenu.items.map(item => item.close()))
    previousMenu = undefined
  }
  const items = await Promise.all(options.map(option => option === 'separator'
    ? PredefinedMenuItem.new({ item: 'Separator' })
    : MenuItem.new({ text: option.text, action: option.action, enabled: option.enabled ?? true })))
  const menu = await Menu.new({ items })
  previousMenu = { menu, items }
  await menu.popup()
}

export function ShelfWindow({ id }: { id: string }) {
  const [bootstrap, setBootstrap] = useState<Bootstrap | null>(null)
  const [items, setItems] = useState<Item[]>([])
  const [selected, setSelected] = useState<string[]>([])
  const [hover, setHover] = useState(false)
  const [revealed, setRevealed] = useState(true)
  const reduceMotion = useReducedMotion()
  const [collapsed, setCollapsed] = useState(false)
  const [preview, setPreview] = useState<Item | null>(null)
  const [dialog, setDialog] = useState<'rename' | 'delete' | null>(null)
  const [name, setName] = useState('')
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null)
  const timer = useRef<number>(0)
  const gesture = useRef<{ x: number; y: number; ids: string[] } | null>(null)
  const sequence = useRef(0)
  const dragDepth = useRef(0)
  const settings = bootstrap?.settings ?? defaults
  const title = bootstrap?.shelves.find(shelf => shelf.id === id)?.name ?? 'Shelf'
  const platform = bootstrap?.platform ?? ''
  useAppearance(settings)

  const flash = useCallback((text: string, error = false) => {
    window.clearTimeout(timer.current)
    setNotice({ text, error })
    timer.current = window.setTimeout(() => setNotice(null), error ? 6800 : 2200)
  }, [])
  const report = useCallback((error: unknown) => flash(describe(error), true), [flash])
  const refresh = useCallback(() => {
    const current = ++sequence.current
    void Promise.all([call<Bootstrap>('bootstrap'), call<Item[]>('get_items')]).then(([state, list]) => {
      if (current !== sequence.current) return
      setBootstrap(state)
      setItems(list)
      setSelected(keys => keys.filter(key => list.some(item => item.id === key)))
    }).catch(report)
  }, [report])
  useEffect(() => { refresh(); return () => window.clearTimeout(timer.current) }, [refresh])
  useEvent('shelves-changed', refresh)
  useEvent('refresh-shelf', refresh)
  useEvent('preferences-changed', refresh)
  useEvent<boolean>('native-hover', setHover)
  useEvent('dock-revealed', () => setRevealed(true))
  useEvent('dock-retracting', () => setRevealed(false))
  useEvent<string>('app-error', report)
  useEvent<number>('drop-feedback', count => { setCollapsed(false); flash(count === 0 ? 'Already on this shelf' : count === 1 ? 'Item added' : `${count} items added`) })

  const height = collapsed ? 54 : preview ? 390 : dialog ? 257 : items.length ? Math.min(536, 108 + items.length * 55) : 281
  useEffect(() => { void call('resize_shelf', { height }).catch(report) }, [height, report])
  const run = useCallback((cmd: string, payload?: Record<string, unknown>) => { void call(cmd, payload).catch(report) }, [report])
  const paste = useCallback(() => {
    void call<number>('paste').then(count => {
      setCollapsed(false)
      flash(count === 0 ? 'Already on this shelf' : count === 1 ? 'Item added' : `${count} items added`)
    }).catch(report)
  }, [flash, report])
  const action = useCallback((item: Item, action: string) => {
    void call('item_action', { id: item.id, action }).then(() => {
      if (action === 'copy') flash('Copied to clipboard')
    }).catch(report)
  }, [flash, report])
  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      const input = event.target instanceof Element && event.target.closest('input, textarea, [contenteditable="true"]')
      if (event.key === 'Escape') {
        if (dialog) setDialog(null)
        else if (preview) setPreview(null)
        else run('hide_window')
      }
      if (input || dialog || preview) return
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'v') { event.preventDefault(); paste() }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'a') { event.preventDefault(); setSelected(items.map(item => item.id)) }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'c' && selected.length === 1) {
        event.preventDefault()
        const item = items.find(item => item.id === selected[0])
        if (item) action(item, 'copy')
      }
      if (event.key === 'Delete' && selected.length) run('remove_items', { ids: selected })
    }
    document.addEventListener('keydown', keydown)
    return () => document.removeEventListener('keydown', keydown)
  }, [action, dialog, items, paste, preview, run, selected])
  const itemMenu = (item: Item) => {
    const hasPath = item.kind !== 'text' && item.kind !== 'url'
    const options: MenuOption[] = [
      { text: 'Quick Preview', action: () => setPreview(item) },
      { text: 'Open', action: () => action(item, 'open'), enabled: !item.missing },
      { text: 'Copy', action: () => action(item, 'copy'), enabled: !item.missing },
    ]
    if (hasPath) options.push({ text: 'Show in File Manager', action: () => action(item, 'reveal'), enabled: !item.missing })
    if ((platform === 'macos' || platform === 'windows')) options.push({ text: 'Share…', action: () => action(item, 'share'), enabled: !item.missing })
    options.push('separator', { text: 'Remove from Shelf', action: () => run('remove_items', { ids: [item.id] }) })
    void nativeMenu(options).catch(report)
  }
  const shelfMenu = () => {
    const options: MenuOption[] = [
      { text: 'New Shelf', action: () => run('new_shelf') },
      { text: 'Rename Shelf…', action: () => { setName(title); setDialog('rename'); setCollapsed(false) } },
      { text: 'Paste from Clipboard', action: paste }, 'separator',
      ...(bootstrap?.shelves ?? []).filter(shelf => shelf.id !== id).map(shelf => ({
        text: `Show ${shelf.name}`, action: () => run('show_shelf', { id: shelf.id }),
      })),
      { text: 'Settings…', action: () => run('open_settings') },
      'separator',
      { text: 'Delete Shelf…', action: () => { setDialog('delete'); setCollapsed(false) } },
    ]
    void nativeMenu(options).catch(report)
  }
  const readyToDrag = (event: React.PointerEvent, item: Item) => {
    if (event.button !== 0 || (event.target as HTMLElement).closest('.icon-button')) return
    const modifier = event.ctrlKey || event.metaKey || event.shiftKey
    const already = selected.includes(item.id)
    const ids = modifier ? (already ? selected.filter(key => key !== item.id) : [...selected, item.id]) : (already ? selected : [item.id])
    setSelected(ids)
    if (ids.includes(item.id)) gesture.current = { x: event.clientX, y: event.clientY, ids }
  }

  const dockPresence = (inside: boolean) => {
    if (settings.dockOnEdge) run('dock_hover', { inside })
  }
  const dragRegion = settings.dockOnEdge ? undefined : true
  const animateDock = settings.dockOnEdge && settings.animate && !reduceMotion
  const dockOnLeft = settings.position === 'left'
  const tabCenter = Math.min(height / 2, 67)
  const top = (tabCenter - 14) / height * 100
  const bottom = (height - tabCenter - 14) / height * 100
  const closed = {
    clipPath: `inset(${top}% ${dockOnLeft ? 94 : 0}% ${bottom}% ${dockOnLeft ? 0 : 94}% round 17px)`,
    x: dockOnLeft ? -7 : 7,
    opacity: 0,
  }
  const open = { clipPath: 'inset(0% 0% 0% 0% round 17px)', x: 0, opacity: 1 }
  const visible = !settings.dockOnEdge || revealed

  // Wait for the saved dock side before drawing the first animation frame.
  if (!bootstrap && !notice) return null

  return <MotionConfig reducedMotion={settings.animate ? 'user' : 'always'} transition={springs}>
    <motion.main className={`shelf flex flex-col ${hover ? 'is-hovered' : ''}`}
      initial={animateDock ? closed : false}
      animate={animateDock ? (visible ? open : closed) : { clipPath: 'none', x: 0, opacity: Number(visible) }}
      transition={animateDock
        ? visible
          ? { clipPath: { duration: .34, ease: [.16, 1, .3, 1] }, x: springs, opacity: { duration: .15 } }
          : { duration: .205, ease: [.45, 0, .75, .3] }
        : { duration: 0 }}
      onPointerEnter={() => dockPresence(true)}
      onPointerLeave={() => dockPresence(false)}
      onDragEnter={event => {
        allowDrop(event)
        if (dragDepth.current++ === 0) { setHover(true); dockPresence(true) }
      }}
      onDragOver={allowDrop}
      onDragLeave={() => {
        dragDepth.current = Math.max(0, dragDepth.current - 1)
        if (dragDepth.current === 0) { setHover(false); dockPresence(false) }
      }}
      onDrop={event => { dragDepth.current = 0; setHover(false); void receiveDrop(event).catch(report) }}
      onPointerUp={() => { gesture.current = null }}
      onPointerCancel={() => { gesture.current = null }}
      onPointerMove={event => {
        const start = gesture.current
        if (!start) return
        if (!(event.buttons & 1)) { gesture.current = null; return }
        if (Math.hypot(start.x - event.clientX, start.y - event.clientY) < 6) return
        gesture.current = null
        run('begin_drag', { ids: start.ids })
      }}>
      <header className="shelf-header" data-tauri-drag-region={dragRegion}>
        <Mark />
        <div className="header-title" data-tauri-drag-region={dragRegion}><strong data-tauri-drag-region={dragRegion}>{title}</strong></div>
        {!settings.dockOnEdge && <GripHorizontal className="window-grip" size={16} data-tauri-drag-region />}
        <div className="header-actions">
          <IconButton title={collapsed ? 'Expand shelf' : 'Collapse shelf'} action={() => setCollapsed(value => !value)}>{collapsed ? <ChevronDown /> : <ChevronUp />}</IconButton>
          <IconButton title="Shelf menu" action={shelfMenu}><Ellipsis /></IconButton>
          <IconButton title="Hide shelf" action={() => run('hide_window')}><X /></IconButton>
        </div>
      </header>
      {!collapsed && <AnimatePresence mode="wait" initial={false}>
        {dialog ? <motion.section className="panel-content" key="dialog" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
          <form onSubmit={event => {
            event.preventDefault()
            const task = dialog === 'rename' ? call('rename_shelf', { name }) : call('delete_shelf')
            void task.then(() => setDialog(null)).catch(report)
          }}>
            <h2>{dialog === 'rename' ? 'Rename shelf' : 'Delete this shelf?'}</h2>
            {dialog === 'rename' ? <label className="rename-label">Shelf name<input autoFocus maxLength={48} value={name} onChange={event => setName(event.target.value)} /></label>
              : <p>This removes the shelf and its entries. Your original files stay where they are.</p>}
            <div className="panel-actions"><button type="button" className="secondary" onClick={() => setDialog(null)}>Cancel</button><button className={dialog === 'delete' ? 'danger' : 'primary'}>{dialog === 'rename' ? 'Save name' : 'Delete shelf'}</button></div>
          </form>
        </motion.section> : preview ? <motion.section className="panel-content preview" key="preview" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
          <div className="preview-title"><h2>{preview.title}</h2><IconButton title="Close preview" action={() => setPreview(null)}><X /></IconButton></div>
          {preview.kind === 'image' && !preview.missing && <Thumbnail item={preview} large />}
          <p className="preview-text">{preview.value}</p>
          {preview.missing && <p className="error-text">Source moved or unavailable. Drop its new location to add it again.</p>}
          <p className="preview-meta">{kindLabel(preview)}{preview.bytes === null ? '' : ` · ${formatBytes(preview.bytes)}`}</p>
          <div className="panel-actions">
            {(platform === 'macos' || platform === 'windows') && !preview.missing && <button className="secondary" onClick={() => action(preview, 'share')}><Share size={14} /> Share</button>}
            <button className="secondary" disabled={preview.missing} onClick={() => action(preview, 'copy')}><Clipboard size={14} /> Copy</button>
            <button className="primary" disabled={preview.missing} onClick={() => action(preview, 'open')}><ExternalLink size={14} /> Open</button>
          </div>
        </motion.section> : <motion.div className="shelf-body flex min-h-0 flex-1 flex-col" key="items" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
          {items.length ? <ul className="item-list min-h-0 flex-1" aria-label="Shelf items">
            {items.map(item => <li key={item.id} className={`item-row ${selected.includes(item.id) ? 'selected' : ''}`}
              onPointerDown={event => readyToDrag(event, item)} onContextMenu={event => { event.preventDefault(); itemMenu(item) }}>
              <Thumbnail item={item} />
              <button className="item-label" title={item.title} onDoubleClick={() => action(item, 'open')} onClick={event => {
                if (event.detail === 0) setPreview(item)
              }}>
                <strong>{item.title}</strong>
                <span>{item.missing ? 'Source unavailable' : [kindLabel(item), item.bytes === null ? '' : formatBytes(item.bytes)].filter(Boolean).join(' · ')}</span>
              </button>
              <span className="item-actions">
                <IconButton title="Quick preview" action={() => setPreview(item)}><Eye /></IconButton>
                <IconButton title="Item actions" action={() => itemMenu(item)}><Ellipsis /></IconButton>
              </span>
            </li>)}
          </ul> : <div className="empty-area flex flex-1 flex-col items-center justify-center">
            <div className="empty-symbol" aria-hidden="true"><ArrowDownToLine size={23} strokeWidth={1.65} /></div>
            <h1>{hover ? 'Release to add' : 'Drop it here'}</h1>
            <p>Files, folders, links and text</p>
          </div>}
          <footer className="shelf-footer">
            <button className="paste" onClick={paste} title="Paste from clipboard"><Clipboard size={14} /> Paste</button>
            <span className="footer-status">{selected.length > 1 ? `${selected.length} selected` : items.length ? `${items.length} ${items.length === 1 ? 'item' : 'items'}` : <kbd>{shortcutLabel(settings.shortcut, platform)}</kbd>}</span>
            <IconButton title="New shelf" action={() => run('new_shelf')}><Plus /></IconButton>
            <IconButton title="Settings" action={() => run('open_settings')}><Settings2 /></IconButton>
          </footer>
        </motion.div>}
      </AnimatePresence>}
      {hover && items.length > 0 && <div className="drop-overlay"><ArrowDownToLine size={25} /> Release to add</div>}
      <AnimatePresence>{notice && <motion.div className={`toast ${notice.error ? 'toast-error' : ''}`} role={notice.error ? 'alert' : 'status'}
        initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }}>
        {!notice.error && <Check size={14} />}{notice.text}
      </motion.div>}</AnimatePresence>
    </motion.main>
  </MotionConfig>
}

export function TargetWindow() {
  const [settings, setSettings] = useState(defaults)
  const [hover, setHover] = useState(false)
  const [expanded, setExpanded] = useState(false)
  const [status, setStatus] = useState('')
  const timer = useRef<number>(0)
  const dragDepth = useRef(0)
  const flash = (text: string) => {
    setStatus(text)
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setStatus(''), 2400)
  }
  useEffect(() => {
    void call<Bootstrap>('bootstrap').then(state => setSettings(state.settings)).catch(console.error)
    return () => window.clearTimeout(timer.current)
  }, [])
  useAppearance(settings)
  useEvent<typeof defaults>('preferences-changed', setSettings)
  useEvent<boolean>('native-hover', setHover)
  useEvent<boolean>('dock-expanded', setExpanded)
  useEvent<number>('drop-feedback', count => flash(count ? `${count} added` : 'Already on shelf'))
  useEvent<string>('app-error', flash)
  const presence = (inside: boolean) => {
    void call('dock_hover', { inside }).catch(error => flash(describe(error)))
  }
  const side = settings.position === 'left' ? 'left' : 'right'
  const label = settings.dockOnEdge ? 'Reveal shelf' : 'Open shelf'
  return <button className={`edge-target ${settings.dockOnEdge ? `dock-tab dock-tab-${side}` : ''} ${hover ? 'edge-hover' : ''}`}
    data-expanded={expanded} data-animate={settings.animate}
    aria-expanded={settings.dockOnEdge ? expanded : undefined}
    title={status || (settings.dockOnEdge ? 'Hover or drop items to reveal your shelf' : 'Drop items or click to open your shelf')}
    aria-label={status || label}
    onClick={() => { void call('show_active').catch(error => flash(describe(error))) }}
    onPointerEnter={() => presence(true)}
    onPointerLeave={() => presence(false)}
    onDragEnter={event => { allowDrop(event); if (dragDepth.current++ === 0) { setHover(true); presence(true) } }}
    onDragOver={allowDrop}
    onDragLeave={() => {
      dragDepth.current = Math.max(0, dragDepth.current - 1)
      if (dragDepth.current === 0) { setHover(false); presence(false) }
    }}
    onDrop={event => {
      dragDepth.current = 0
      setHover(false)
      void receiveDrop(event).catch(error => flash(describe(error)))
    }}>
    {status.endsWith('added') ? <Check size={17} /> : settings.dockOnEdge ? <ArrowDownToLine size={17} strokeWidth={1.9} /> : <ArrowUpRight size={24} strokeWidth={1.8} />}
  </button>
}
