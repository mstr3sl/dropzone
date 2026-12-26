import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef } from 'react'

export interface Settings {
  shortcut: string
  appearance: 'system' | 'light' | 'dark'
  transparency: boolean
  width: number
  position: 'left' | 'center' | 'right'
  shake: boolean
  edgeTarget: boolean
  dockOnEdge: boolean
  hideEmpty: boolean
  alwaysOnTop: boolean
  animate: boolean
  cleanupDays: number
  startup: boolean
}
export const defaults: Settings = {
  shortcut: 'CommandOrControl+Shift+Space', appearance: 'dark', transparency: true,
  width: 360, position: 'right', edgeTarget: false, dockOnEdge: true, shake: false, hideEmpty: false, alwaysOnTop: true,
  animate: true, cleanupDays: 0, startup: false,
}
export interface Shelf { id: string; name: string }
export interface Item {
  id: string
  kind: 'text' | 'url' | 'file' | 'folder' | 'image'
  title: string
  value: string
  bytes: number | null
  missing: boolean
  managed: boolean
}
export interface Bootstrap { settings: Settings; shelves: Shelf[]; platform: string; shortcutUnavailable: boolean }
export const call = invoke
export const describe = (error: unknown) => error instanceof Error ? error.message : String(error)

export function useEvent<T>(event: string, callback: (value: T) => void) {
  const latest = useRef(callback)
  useEffect(() => { latest.current = callback }, [callback])
  useEffect(() => {
    const off = listen<T>(event, data => latest.current(data.payload))
    return () => { void off.then(stop => stop()).catch(console.error) }
  }, [event])
}

export function formatBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB', 'TB', 'PB']
  let value = bytes / 1024
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++ }
  return `${value.toLocaleString(undefined, { maximumFractionDigits: value < 10 ? 1 : 0 })} ${units[unit]}`
}

export function shortcutLabel(value: string, platform: string) {
  return value.split('+').map(key => {
    if (key === 'CommandOrControl') return platform === 'macos' ? '⌘' : 'Ctrl'
    if (platform !== 'macos') return key
    return ({ Shift: '⇧', Alt: '⌥', Control: '⌃', Command: '⌘', Super: '⌘' })[key] ?? key
  }).join(platform === 'macos' ? ' ' : ' + ')
}
