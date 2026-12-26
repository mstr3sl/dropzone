import type { DragEvent } from 'react'
import { call } from './api'

interface WebViewBridge {
  postMessageWithAdditionalObjects(message: string, objects: File[]): void
}
const bridge = () => (window as typeof window & { chrome?: { webview?: WebViewBridge } }).chrome?.webview

export function allowDrop(event: DragEvent) {
  event.preventDefault()
  event.dataTransfer.dropEffect = 'copy'
}

export async function receiveDrop(event: DragEvent) {
  event.preventDefault()
  const transfer = event.dataTransfer
  const files = Array.from(transfer.files)
  const links = transfer.getData('text/uri-list').split(/\r?\n/).filter(line => /^https?:\/\//i.test(line))
  const text = links.length ? links.join('\n') : transfer.getData('text/plain')
  const native = bridge()
  if (files.length && native) {
    native.postMessageWithAdditionalObjects('dropzone-file-drop', files)
    return
  }
  if (text && !files.length) {
    await call('drop_text', { text })
    return
  }
  if (files.length && !Array.from(transfer.types).includes('text/uri-list')) {
    const images = files.filter(file => file.type.startsWith('image/'))
    for (const file of images) {
      if (file.size > 40 * 1024 * 1024) throw new Error('Dropped image exceeds 40 MiB.')
      const data = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader()
        reader.onerror = () => reject(new Error('This image could not be read.'))
        reader.onload = () => resolve(String(reader.result).split(',')[1])
        reader.readAsDataURL(file)
      })
      await call('drop_image', { data })
    }
  }
}
