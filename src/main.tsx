import { createRoot } from 'react-dom/client'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { ShelfWindow, TargetWindow } from './shelf'
import { SettingsWindow } from './settings'
import './styles.css'

const label = getCurrentWindow().label
createRoot(document.getElementById('root')!).render(
  label === 'settings' ? <SettingsWindow /> : label === 'drop-target' ? <TargetWindow /> : <ShelfWindow id={label.slice(6)} />,
)
