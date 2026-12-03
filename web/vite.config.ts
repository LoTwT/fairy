import { createReadStream, existsSync, statSync } from 'node:fs'
import { basename, resolve } from 'node:path'
import type { IncomingMessage, ServerResponse } from 'node:http'
import { defineConfig, type Plugin } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'

const LOCAL_BUNDLE_DIR = resolve(import.meta.dirname, '.local-bundle')

function localBundleMiddleware(
  req: IncomingMessage,
  res: ServerResponse,
  next: () => void,
) {
  const urlPath = (req.url ?? '').split('?')[0]
  if (
    urlPath !== '/bundle-manifest.json' &&
    !/^\/bundle-[A-Za-z0-9._-]+\.json(\.gz)?$/.test(urlPath)
  ) {
    next()
    return
  }

  const fileName = basename(urlPath)
  const filePath = resolve(LOCAL_BUNDLE_DIR, fileName)
  if (!filePath.startsWith(LOCAL_BUNDLE_DIR) || !existsSync(filePath)) {
    next()
    return
  }

  const stat = statSync(filePath)
  const isGz = fileName.endsWith('.gz')
  res.statusCode = 200
  res.setHeader('Content-Type', isGz ? 'application/gzip' : 'application/json; charset=utf-8')
  res.setHeader('Content-Length', String(stat.size))
  res.setHeader('Cache-Control', 'no-cache')
  createReadStream(filePath).pipe(res)
}

function serveLocalBundlePlugin(): Plugin {
  return {
    name: 'fairy-local-bundle-dev-server',
    configureServer(server) {
      server.middlewares.use(localBundleMiddleware)
    },
    configurePreviewServer(server) {
      server.middlewares.use(localBundleMiddleware)
    },
  }
}

export default defineConfig({
  plugins: [vue(), tailwindcss(), serveLocalBundlePlugin()],
  worker: {
    format: 'es',
  },
  build: {
    target: 'es2022',
    sourcemap: false,
  },
  server: {
    host: '127.0.0.1',
    port: 5173,
  },
})
