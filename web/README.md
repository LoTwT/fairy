# Fairy Web 工作台

基于 Vue 3 + Vite + TypeScript + Tailwind CSS 与 `fairy-wasm` 的纯前端离线静态伤害分析工作台（支持 3.3 / 3.4 运行包，默认指向 3.4）。全部面板、伤害乘区、增益差值、词条收益、背包配装优化与外部 JSON 导入均在浏览器 Web Worker 内由 `fairy-wasm` 执行，前端零公式重复，不上传任何用户配装或隐私数据。

## 本地开发

在仓库根目录执行：

```sh
# 1. 编译 fairy-wasm 并从本地 Nanoka 3.4 快照生成 web/.local-bundle/（含 bundle-manifest.json；
#    若检测到 data/rules/、data/raw/ 或 crates/ 比缓存更新会自动重建运行包）
./scripts/build-web-wasm.sh --dev --with-local-bundle 3.4

# 2. 安装前端依赖
pnpm --dir web install

# 3. 启动本地开发服务器（默认 http://127.0.0.1:5173）
pnpm --dir web dev
```

生产构建与本地验证：

```sh
./scripts/build-web-wasm.sh --release --with-local-bundle 3.4
pnpm --dir web typecheck
pnpm --dir web test
pnpm --dir web build
pnpm --dir web preview
```

> **构建隔离说明**：本地生成的运行包位于 `web/.local-bundle/`（不在 `web/public/` 下），仅由 Vite dev / preview 中间件在本地挂载；`pnpm --dir web build` 产出的 `web/dist/` **绝对不会夹带** `bundle-*.json*` 或 `bundle-manifest.json`。

## 运行包加载策略与缓存刷新

前端按以下优先级自动加载离线静态运行包，并通过浏览器 IndexedDB 缓存解压后的字节与 SHA-256 / `snapshot_sha256` / `schema_version`：

1. **环境变量 `VITE_BUNDLE_URL`**：适合公开部署，可指向 `bundle-manifest.json` 或直接指向 `bundle-3.4.<sha8>.json.gz`（推荐托管于 Cloudflare R2 并开启 `Access-Control-Allow-Origin`）。
2. **同源清单 `/bundle-manifest.json` -> `/bundle-3.4.json.gz` / `/bundle-3.4.json`**（兼容 `3.3` 回退）：本地开发由 Vite 中间件从 `web/.local-bundle/` 提供，命中 IndexedDB 缓存时自动以 `no-cache` 比对 manifest 的 `sha256`，运行包更新后自动拉新并失效旧缓存。
3. **手动拖入 / 选择本地文件**：未配置远端或同源运行包时，用户可在浏览器中拖入 `fairy-bundle-3.4.json` 或 `.json.gz`，缓存至本地 IndexedDB 离线复用。

> **隐私与快照隔离说明**：`data/raw/`、`web/.local-bundle/`、`web/public/bundle-*.json*`、`web/src/wasm/`、`web/dist/` 与 `web/node_modules/` 均已纳入 `.gitignore`。导入 Enka 展柜时引擎自动对账号 UID 执行不可逆短哈希，前端仅在本地存储脱敏后的角色构筑与驱动盘背包，不保存原始 JSON、明文 UID 或昵称。构筑快照导出/导入与本地自动保存恢复统一使用带格式版本（`format_version`）和规则包版本/指纹（`schema_version`、`game_version`、`snapshot_sha256`、`content_sha256`）的脱敏快照格式，仅记录当前队伍、装备/手填面板、排轴、敌人场地与增益覆盖，不包含原始 UID 或驱动盘背包，且损坏或不兼容快照不会覆盖当前有效构筑。

## Cloudflare Pages 公开部署

Cloudflare Pages 默认构建镜像不包含 Rust 与 `wasm-pack`，**推荐使用 GitHub Actions + `wrangler pages deploy` 发布**：

1. 在 GitHub Actions workflow 中安装 Rust (`wasm32-unknown-unknown`)、`wasm-pack` 与 `pnpm`：
   ```sh
   ./scripts/build-web-wasm.sh --release
   pnpm --dir web install --frozen-lockfile
   VITE_BUNDLE_URL="https://<your-r2-domain>/bundle-manifest.json" pnpm --dir web build
   npx wrangler pages deploy web/dist --project-name fairy-workbench
   ```
2. **R2 运行包与清单托管（不入库 `data/raw/`）**：
   - 上传内容寻址压缩包 `bundle-3.4.<sha8>.json.gz`（可配置长缓存 `Cache-Control: public, max-age=31536000, immutable`）与 `bundle-manifest.json`（配置 `Cache-Control: no-cache`）至 Cloudflare R2。
   - `bundle-manifest.json` 格式：
     ```json
     {
       "file": "bundle-3.4.<sha8>.json.gz",
       "sha256": "<64-hex-sha256-of-uncompressed-json>",
       "schema_version": 1,
       "game_version": "3.4"
     }
     ```
   - 为 R2 桶配置允许 Pages 域名的 `GET` CORS 规则。若不设置 `VITE_BUNDLE_URL`，应用仍可正常打开并引导用户首次拖入本地运行包。
3. `web/public/_headers` 已为 `/assets/*.wasm` 配置独立无重叠的 `Content-Type: application/wasm` 与不可变缓存头；因不使用 `SharedArrayBuffer`，无需配置 COOP/COEP。
