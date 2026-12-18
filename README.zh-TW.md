<div align="center">
  <img src="assets/logo.png" alt="7paws" width="128" height="128" />
  <h1>7paws</h1>
  <p>Windows 與 macOS 的 3D 桌面寵物<br>全域鍵鼠反應 · 照片或 AI 訂製專屬貓咪 · 摸貓呼嚕 · 點擊穿透</p>
  <p><a href="https://github.com/7wdn/7paws">GitHub</a> &nbsp;|&nbsp; <a href="https://github.com/7wdn/7paws/releases">下載</a> &nbsp;|&nbsp; <a href="https://github.com/7wdn/7paws/issues">回饋</a></p>
  <p>語言：<a href="README.en.md">English</a> · <a href="README.md">简体中文</a> · <b>繁體中文</b></p>
</div>

<div align="center">
  <a href="https://github.com/7wdn/7paws/releases"><img src="https://img.shields.io/github/v/release/7wdn/7paws?include_prereleases&amp;style=flat-square" alt="Release" /></a>
  <a href="https://github.com/7wdn/7paws"><img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS-blue?style=flat-square" alt="Platforms" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green?style=flat-square" alt="License" /></a>
  <a href="https://github.com/7wdn/7paws/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/7wdn/7paws/ci.yml?branch=main&amp;style=flat-square" alt="CI" /></a>
</div>

<div align="center">
  <table>
    <tr>
      <td align="center">
        <img src="assets/demo-dami.gif" alt="大咪：小貓敲鍵盤時跟著按鍵抬爪" width="360" /><br />
        <sub>大咪</sub>
      </td>
      <td align="center">
        <img src="assets/demo-mianmian.gif" alt="面面：黑色小貓在鍵盤前跟著按鍵抬爪" width="360" /><br />
        <sub>面面</sub>
      </td>
    </tr>
  </table>
</div>

## 目錄

- [功能特性](#功能特性)
- [下載安裝](#下載安裝)
- [macOS 首次開啟](#macos-首次開啟)
- [Windows 安裝](#windows-安裝)
- [全螢幕遊戲](#全螢幕遊戲)
- [Windows 7 相容版](#windows-7-相容版)
- [使用方式](#使用方式)
- [AI 助理接入（MCP）](#ai-助理接入mcp)
- [預設設定](#預設設定)
- [技術棧](#技術棧)
- [從原始碼建置](#從原始碼建置)
- [專案結構](#專案結構)
- [瀏覽器預覽](#瀏覽器預覽)
- [隱私與安全](#隱私與安全)
- [目前範圍](#目前範圍)
- [發佈](#發佈)
- [貢獻者](#貢獻者)
- [開源授權](#開源授權)

## 功能特性

### 互動

- **全域鍵鼠反應** — 不需要視窗焦點，在任何應用程式裡打字或移動滑鼠都會觸發動作。
- **滾輪反應** — 滾動滑鼠滾輪時，桌面小滑鼠跟著滾動，中間按鍵縫閃一下目前毛色的眼睛色。
- **定時語音提醒** — 設定裡可按分鐘間隔開啟語音提醒，時間到用系統本機語音朗讀自訂內容，同時在小貓上方彈出文字氣泡，約 10 秒後自動消失；氣泡不搶焦點、點擊穿透，可在設定裡單獨關閉「文字提醒」。提醒後自動重新計時，提醒內容留空時跳過朗讀。
- **3D 小貓** — 圓潤的程序化模型，提供十三種毛色；可以新增任意多隻「我的貓」，用自家貓咪的照片取色、手調色槽（含異瞳）和花紋，或直接讓 AI 透過內建 MCP 產生配色與斑紋；會敲鍵、看游標、伸爪搆滑鼠，閒置後睡覺。
- **小貓換班** — 切換內建毛色或「我的貓」時，新貓以短腿撐地的站姿入場，與舊貓側身拱背、歪頭瞪眼，對峙時完整播放爭吵音效，播完後舊貓再壓耳縮身、怯怯退場，新貓接管鍵盤；編輯目前小貓的配色不會觸發換班。原生版設定中的「切換小貓時對峙」預設開啟，關閉後直接切換，不播放對峙動畫和音效。
- **閒置自由動作** — 短暫無操作後隨機舔爪、舔毛、揣手或蜷縮，也會伸懶腰、打哈欠和甩尾巴；動作平滑銜接，按鍵、滑鼠、摸貓或拖曳時立即結束，可在設定裡關閉。
- **摸貓與拖曳** — 按住頭部是撫摸，按住身體拖曳視窗；頭部判定由渲染器射線偵測。
- **呼嚕聲** — 內建呼嚕錄音，WebAudio 循環播放並平滑淡入淡出；按住呼嚕和睡眠呼嚕可獨立開關。

### 桌面

- **點擊穿透與始終置頂** — 透明區域不影響桌面操作；需要完全不擋滑鼠時可在設定選單或托盤裡鎖定穿透，按住 `Alt` 暫時恢復滑鼠操作。不想壓在其他視窗上時可以關閉始終置頂。托盤或選單列圖示可顯示、隱藏小貓。
- **全螢幕遊戲置頂守衛** — Windows 10/11 無邊框或全螢幕最佳化模式下持續恢復小貓置頂，不搶遊戲焦點；獨佔式全螢幕和反作弊遊戲不保證覆蓋。關閉始終置頂後守衛不再生效。
- **macOS 多螢幕與桌面** — 在不同縮放倍率的螢幕之間拖曳小貓後，仍可點擊、摸貓和繼續拖曳；小貓與設定視窗在所有 Spaces 中顯示，切換桌面或進入全螢幕應用程式時無需重新開啟。
- **65% / 98 / 104 鍵盤** — 同一個安裝檔內執行時切換，預設 65% 緊湊配置；98 鍵在保留 F 區、導覽島和數字鍵盤的同時比 104 鍵更窄。
- **介面多語言** — 設定視窗、右鍵選單、托盤選單與提醒朗讀支援 English、简体中文、繁體中文，預設跟隨系統語言，可在設定裡固定切換；安裝程式隨系統語言選擇 English / 简体中文 / 繁體中文。
- **直播綠幕** — 設定裡一鍵給小貓視窗鋪上綠幕、藍幕或洋紅幕，OBS 或直播姬直接視窗擷取加色度鍵即可；單視窗實現，macOS 同樣可用。
- **隱私模式** — 只保留左右手動作提示，不顯示具體按鍵。
- **設定持久化** — 毛色、大小、配置、睡眠時間和各項開關儲存到本機。
- **檢查更新** — 設定視窗右上角點一次，與 GitHub 最新 Release 比對版本，有新版時引導到發佈頁。

## 下載安裝

安裝檔發佈在 [GitHub Releases](https://github.com/7wdn/7paws/releases)。

本分支的 [v0.6.0 GPUI（Windows）](https://github.com/7wdn/7paws/releases/tag/v0.6.0-gpui.1) 是獨立預發佈，僅提供 Windows x64/ARM64 安裝版與可攜版。macOS 與舊版 Tauri 包繼續從 [正式版 v0.6.0](https://github.com/7wdn/7paws/releases/tag/v0.6.0) 下載；macOS 原生包仍為測試建置，不包含在本次 GPUI Release 中。

| 平台 | 安裝檔 | 說明 |
| --- | --- | --- |
| Windows x64 | `*-x64-setup.exe` | Windows 10/11 x64 |
| Windows ARM64 | `*-arm64-setup.exe` | Windows ARM64；安裝程式為 x86，應用程式為原生 ARM64 |
| Windows x64 GPUI 安裝版 | `*_x64-gpui-setup.exe` | 使用者層級安裝；包含主程式與 GPUI 設定程式，不需要 WebView2 |
| Windows ARM64 GPUI 安裝版 | `*_arm64-gpui-setup.exe` | Windows ARM64 使用者層級安裝；安裝程式為 x86 |
| Windows x64 可攜版 | `*-x64-portable.zip` | 解壓後雙擊執行，無需安裝；需要系統已安裝 WebView2 Runtime |
| Windows ARM64 可攜版 | `*-arm64-portable.zip` | 同上 |
| Windows x64 GPUI 可攜版 | `*_x64-gpui-portable.zip` | Win32/D3D11 版；同一壓縮包包含 `7paws.exe` 與 `7paws-settings.exe`，不需要 WebView2 |
| Windows ARM64 GPUI 可攜版 | `*_arm64-gpui-portable.zip` | 原生 ARM64 版；同上 |
| Windows 7 SP1 x64 相容可攜版 | `*-win7-x64-portable.zip` | 非官方相容建置；內建 WebView2 109 固定執行階段，解壓後本機執行 |
| macOS Intel | `*-x64.dmg` | Intel Mac |
| macOS Apple Silicon | `*-aarch64.dmg` | Apple Silicon |
| macOS Intel 原生版 | `*-x86_64-native.dmg` / `*-x86_64-native-app.zip` | AppKit/Metal 原生版，需要 macOS 12+ |
| macOS Apple Silicon 原生版 | `*-arm64-native.dmg` / `*-arm64-native-app.zip` | AppKit/Metal 原生版，需要 macOS 12+ |

每個 Release 附帶 `SHA256SUMS.txt`，正文是該版本的更新日誌。Windows 安裝程式跟隨系統語言，內建 English、简体中文和繁體中文。歷史改動見 [CHANGELOG.md](CHANGELOG.md)。

目前發佈包未簽章、未公證。macOS 首次開啟可能需要手動放行；Windows 未簽章安裝檔可能觸發 SmartScreen。

## macOS 首次開啟

把對應架構的 `7paws.app` 拖進「應用程式」後：

- 如果提示「無法驗證開發者」或「已損毀」，在終端機執行：

```bash
xattr -cr /Applications/7paws.app
```

- 開啟「系統設定 → 隱私權與安全性」，在 **輔助使用**（macOS 26/27 顯示為「裝置控制與資料存取」）和 **輸入監控** 中勾選 7paws，然後完全結束應用程式再重新開啟。
- 只需要這兩項權限，沒有第三處。
- Apple Silicon 使用 `aarch64` 包，Intel 使用 `x64` 包；不要在 DMG 或下載目錄裡直接執行。

如果勾選後提示仍在：

1. 從選單列徹底結束 7paws，確認沒有殘留處理程序；
2. 確認應用程式位於 `/Applications`，且架構與機器一致；
3. 清除隔離屬性和舊授權：

```bash
xattr -cr /Applications/7paws.app
tccutil reset All com.qoder.7paws
```

4. 在「輔助使用」和「輸入監控」中用 **+** 重新加入 `/Applications/7paws.app`，開啟兩個開關；完全結束後重新啟動。
5. macOS 26/27 上如果開關已經開啟、但啟動時仍彈出「7paws 想控制此 Mac 並取用你的資料」：先把兩個開關關掉再打開，讓系統把授權重新綁定到目前建置，然後完全結束並重新啟動。發佈包使用 ad-hoc 簽章，授權綁定到具體建置，升級後可能需要重新確認一次。
6. 如果仍然無效，正式發佈需要 Developer ID 簽章與公證。

## Windows 安裝

- 舊版 Tauri 安裝檔需要 Microsoft Edge WebView2 Runtime，並會在安裝時自動嘗試補齊；GPUI `*-gpui-setup.exe` 不依賴 WebView2。
- 如果提示 **Could not find the WebView2 Runtime**，常見於 Windows 10 LTSC、精簡版或移除了 Edge 的系統。可安裝微軟官方的 [Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)，安裝後重新開啟 7paws。離線環境請先在可上網的機器下載安裝程式，再複製到目標機器。
- 未簽章安裝檔可能顯示「未知的發行者」；確認檔案來自本儲存庫的 Releases 後，可以選擇「更多資訊 → 仍要執行」。
- 舊版 Windows ARM64 Tauri 安裝檔需要 ARM64 WebView2 Runtime；原生 ARM64 安裝檔不需要。
- GPUI 安裝版首次按目前使用者安裝到 `%LOCALAPPDATA%\Programs\7paws`，安裝程式、捷徑和系統「已安裝的應用程式」中的名稱均為 `7paws`。它會建立開始功能表捷徑，完成頁預設勾選「建立桌面捷徑」，可取消；升級舊的原生安裝時沿用原目錄，並遷移舊的 `7paws Native` 捷徑。設定與自訂貓保存在 `%APPDATA%\7paws`，解除安裝時保留。
- Windows 原生可攜版可在設定頁建立桌面捷徑；捷徑指向目前的 `7paws.exe`，不會複製檔案或執行階段。安裝版不顯示該入口。
- Windows 7 SP1 x64 相容版的安裝與限制見下文。

## 全螢幕遊戲

- Windows 10/11 會持續檢查小貓的 topmost 狀態和前景視窗 Z 順序；被無邊框或全螢幕最佳化遊戲蓋住時，自動恢復置頂且不搶焦點。
- 設定視窗開啟、拖曳小貓或隱藏小貓時暫停守衛。
- 如果遊戲本身以系統管理員權限執行，可在設定頁選擇「以系統管理員身分重新啟動」。此操作不會自動提權，需要你確認 UAC。
- 可開啟「預設以系統管理員身分執行」，下次啟動時視需要請求 UAC；已經提權時不會循環提示。預設關閉，開機自動啟動也可能因此彈出 UAC。
- 獨佔式全螢幕、使用核心反作弊的遊戲可能禁止其他視窗覆蓋；建議使用無邊框視窗化，必要時暫停或隱藏小貓。

## Windows 7 相容版

- 僅提供 **Windows 7 SP1 x64** 非官方相容可攜包 `*-win7-x64-portable.zip`，不支援 x86 和 Windows 8。
- 解壓全部檔案，保持 `7paws.exe` 與 `WebView2Runtime` 同層，並從本機磁碟執行；不要從 UNC 或網路路徑執行。
- 內建 WebView2 **109.0.1518.78** 固定執行階段，不自動更新；正常 Windows 10/11 安裝檔仍使用系統 Evergreen Runtime。
- 小貓透過原生分層視窗呈現，影格率約 30fps，影格緩衝與視窗實際尺寸對齊；設定視窗使用不透明背景，不顯示工作列圖示。
- Windows 7 和 Runtime 109 均已停止安全維護，相容包不代表官方或安全支援。

## 使用方式

- 右鍵小貓開啟設定視窗，視窗出現在貓的旁邊，可拖曳標題列移動；點外部、按 `Esc` 或右上角關閉。
- 按住貓頭是摸貓；按住身體拖曳視窗。
- 托盤圖示（macOS 為選單列圖示）左鍵顯示或隱藏小貓；選單可切換鎖定滑鼠穿透、開啟設定或結束。
- 設定選單可切換毛色（含「我的貓」：新增、照片取色、毛色碼匯入匯出、給兩隻眼睛分別配色的異瞳色槽，命名多隻隨意切換）、鍵盤配置、介面語言、睡眠時間、直播綠幕、滑鼠左右手、始終置頂、鎖定滑鼠穿透、托盤圖示、開機自動啟動、隱私模式、呼嚕開關、按鍵字母和定時語音提醒。
- 鎖定滑鼠穿透後整窗不接收滑鼠操作，按住 `Alt` 可臨時拖曳或右鍵開啟選單。
- 大小滑桿拖曳時只預覽百分比，放開後套用。
- 設定視窗右上角可以檢查更新、開啟 GitHub 儲存庫，底部顯示目前版本。

### 直播綠幕

1. 在設定頁的「直播擷取」裡開啟「直播綠幕」，按小貓的配色選擇去背背景：綠幕 `#00FF00`、藍幕 `#0000FF` 或洋紅幕 `#FF00FF`。開啟後小貓視窗變成整塊不透明幕布，並按 100% 不透明度輸出。
2. 在 OBS 或直播姬裡新增「視窗擷取」，選擇 7paws 小貓視窗。OBS 建議使用 **Windows 10（1903 及以上）** 擷取方式；macOS 需要先給 OBS 開啟「螢幕錄影」權限。
3. 新增「色度鍵 / 去背」濾鏡，顏色與設定的去背背景一致。貓的毛色或眼睛含有背景色時，換另一種幕色。
4. 開啟綠幕期間視窗是鋪滿的幕布，點擊仍按貓形命中區域穿透；擷取解析度跟隨桌寵大小，直播前可把大小調到 100% 或更大。用托盤隱藏小貓會停止擷取；關閉「直播綠幕」即恢復透明桌寵。

直播綠幕完全在本機渲染，不開啟網路連接埠。定時提醒的文字氣泡是獨立小視窗，按視窗擷取桌寵時不會出現在直播畫面裡。

### 設定介面

<div align="center">
  <table>
    <tr>
      <td align="center">
        <img src="assets/settings-custom-cat.png" alt="我的貓：含異瞳的色槽、花紋、斑紋與照片取色" width="200" /><br />
        <sub>我的貓：異瞳色槽、花紋與斑紋</sub>
      </td>
      <td align="center">
        <img src="assets/settings-mcp.png" alt="毛色碼與 AI 接入（MCP）設定" width="200" /><br />
        <sub>毛色碼與 AI 接入（MCP）</sub>
      </td>
      <td align="center">
        <img src="assets/settings-toggles.png" alt="透明度、睡眠時間與各項開關" width="200" /><br />
        <sub>透明度、睡眠與各項開關</sub>
      </td>
    </tr>
  </table>
</div>

## AI 助理接入（MCP）

7paws 內建一個不依賴 Node/Python 的 stdio MCP 服務。照片由你發給 AI 用戶端，AI 讀取後產生配色、花紋和斑紋，執行中的小貓約 1 秒內熱更新，無需重新啟動。

### 設定

1. 右鍵小貓開啟設定，找到「AI 接入（MCP）」，確認開關已開啟。
2. 在用戶端下拉裡選擇你用的 AI 工具（Qoder 優先，共 15 個：Claude Code、Cursor、CodeBuddy、ZCode、TRAE、VS Code、Windsurf、Codex、DeepSeek Harness、OpenCode、Pi、Cherry Studio、WorkBuddy、Antigravity）。
3. 點「複製」，把產生的設定貼到下拉下方提示的檔案（如 `~/.qoder/mcp.json`）或用戶端設定頁，然後重新載入 MCP 設定或重新啟動用戶端。

通用的 stdio 設定形如（`command` 指向 7paws 程式路徑，也可以用 `~/.7paws-mcp/7paws.exe` 這類固定副本，避免開發時佔用安裝/建置目錄）：

```json
{
  "mcpServers": {
    "7paws": {
      "command": "安裝目錄\\7paws.exe",
      "args": ["--mcp"]
    }
  }
}
```

### 工具

| 工具 | 作用 |
| --- | --- |
| `get_cat_schema` | 配色語意、四種花紋、斑紋座標與範本；AI 通常會先讀它 |
| `list_cats` | 列出內建與自訂貓，標出目前啟用的貓 |
| `upsert_cat` | 建立或覆寫一隻貓（毛色、花紋、斑紋），可立即切換 |
| `switch_cat` | 按 id 切換目前小貓 |
| `delete_cat` | 刪除一隻自訂貓 |

### 對 AI 這樣說

把照片直接拖進對話，或者只用文字描述，例如：

- 「用 7paws MCP 按這張照片給我捏一隻貓：先讀 schema，再按照片選毛色、花紋和斑紋，用新的 id，做完切過去。」
- 「牠額頭有一道深色豎紋、胸口是白的、背上有一大塊橘色，把這三處寫進 spots。」
- 「剛才那隻貓的白胸口往上挪一點、再放大一圈。」
- 「把目前這隻改成三花：奶白底，橘色和黑色斑塊，眼睛換成琥珀色。」
- 「牠有異瞳：一隻眼睛藍色、一隻琥珀色。」
- 「列出我所有的貓，然後切回乳牛貓。」
- 「這隻不像，刪掉牠。」

斑紋由 AI 按 schema 裡的 uv 座標擺放，第一版位置可能有偏差；直接告訴它往哪邊挪、放大還是縮小，它會改座標重新套用，每次約 1 秒上螢幕。

### 說明

- 斑紋（spots）目前只支援頭部和身體（每隻最多 24 處），四肢和尾巴暫不支援；座標 0.25 為正面中心、0.75 為背面，schema 內附額頭紋、眼罩、白胸口、背部色塊範本。
- 關閉「允許 AI 接入（MCP）」後，工具呼叫會傳回明確提示；重新開啟即可恢復，無需重新啟動用戶端。
- 自訂貓儲存在設定檔同目錄的 `cats.json`，應用程式執行時輪詢檔案變化並熱更新；設定視窗裡也能給「我的貓」產生毛色碼，複製分享或貼上匯入。
- 照片只發給 AI 用戶端；除使用者主動點擊「檢查更新」時讀取 GitHub 版本號外，7paws 本身沒有任何網路請求。
- 升級安裝時，安裝程式會透過 Windows Restart Manager 偵測佔用（包括 AI 用戶端拉起的 `--mcp` 處理程序）並提示關閉後繼續；完成後重新啟動 AI 用戶端即可恢復 MCP。若 AI 用戶端以系統管理員身分執行，需要先手動結束它再升級。

## 預設設定

| 設定 | 預設值 |
| --- | --- |
| 大小 | 60%（可調 10%–150%） |
| 透明度 | 100%（可調 10%–100%） |
| 鍵盤配置 | 65% 緊湊 |
| 介面語言 | 跟隨系統（可固定為 English / 简体中文 / 繁體中文） |
| 直播綠幕 | 關閉 |
| 直播去背背景 | 綠幕（`#00FF00`） |
| 毛色 | 乳牛貓 |
| 我的貓 | 無（設定裡點「＋ 新增」，或讓 AI 透過 MCP 建立） |
| 睡眠時間 | 5 分鐘 |
| 閒置自由動作 | 開啟 |
| 切換小貓時對峙（原生版） | 開啟 |
| 按住呼嚕聲 | 開啟 |
| 自動睡眠呼嚕聲 | 關閉 |
| 顯示按鍵字母 | 開啟 |
| 定時語音提醒 | 關閉 |
| 文字提醒 | 開啟 |
| 提醒內容 | 空 |
| 提醒間隔 | 30 分鐘（可調 1–1440） |
| 始終置頂 | 開啟 |
| 顯示托盤圖示 | 開啟 |
| 允許 AI 接入（MCP） | 開啟 |
| 開機自動啟動 | 關閉 |
| 預設以系統管理員身分執行 | 關閉 |
| 滑鼠在左手邊 | 關閉 |
| 鎖定滑鼠穿透 | 關閉 |
| 隱私模式 | 關閉 |

設定檔位置：

- Windows：`%APPDATA%\7paws\settings.json`
- macOS：`~/Library/Application Support/7paws/settings.json`

macOS 的開機自動啟動透過 `~/Library/LaunchAgents/com.qoder.7paws.plist` 註冊。

## 技術棧

- **Windows 原生版（本分支）** — `native/` Rust 工作區；Win32 + D3D11 繪製桌寵，GPUI 設定視窗，Media Foundation + WASAPI 播放本機音訊，無 WebView。
- **舊版桌面外殼** — Tauri 2 + Rust；全域鍵鼠鉤子、視窗、托盤、點擊穿透和設定持久化。
- **舊版前端** — TypeScript + Vite，無 UI 框架；three.js + WebGL 渲染 3D 小貓。
- **輸入** — Windows 低階鍵鼠鉤子；macOS CGEventTap（輔助使用 + 輸入監控）。
- **舊版音訊** — WebAudio 播放內建呼嚕錄音，無網路音訊資源；沒有網路請求、帳號或遙測。

## 從原始碼建置

本分支的 Windows 原生版，在 `native/` 中使用其指定的 Rust 工具鏈建置。以下為 x64 指令；ARM64 使用 `aarch64-pc-windows-msvc` 目標：

```powershell
cd native
cargo build --release --locked --target x86_64-pc-windows-msvc -p sevenpaws-app -p sevenpaws-ui
.\target\x86_64-pc-windows-msvc\release\7paws.exe
```

原生桌寵與 GPUI 設定程式分別為 `native/target/x86_64-pc-windows-msvc/release/7paws.exe` 和同目錄的 `7paws-settings.exe`；兩者都不使用 WebView。

安裝 NSIS 後，可從儲存庫根目錄產生目前使用者層級的安裝檔；`-Arch arm64` 用於 ARM64：

```powershell
pwsh .\scripts\package-native-windows.ps1 -Arch x64
```

產物為 `native/target/native-bundle/7paws_<version>_x64-gpui-setup.exe`。CI 會對 x64 包執行靜默安裝、執行中 MCP 處理程序鎖偵測、檔案與解除安裝登錄項目檢查，再執行解除安裝。

需要提供測試人員下載構建包時，可在 GitHub Actions 手動執行 **Build native test bundles**。工作流程只上傳測試 artifact，不建立 Release：Windows 會提供 x64/ARM64 安裝程式與同時包含兩個執行檔的 portable 壓縮包，macOS 會提供 Intel/Apple Silicon 的 DMG 與 app zip。ARM64 包需要在 ARM64 Windows 裝置上安裝驗證；macOS 包需要在 macOS 真機驗證權限、輸入與視窗行為。

macOS 原生版正在對齊，使用 AppKit 視窗、Metal 繪製與本機音訊，不依賴 WebView。目前原生測試包需要 macOS 12+（設定 UI 相依套件的最低要求）；macOS 10.15/11 暫時繼續使用 Tauri 版。在 macOS 安裝 Xcode Command Line Tools 後建置測試包：

```bash
bash scripts/package-native-macos.sh aarch64-apple-darwin
# Intel: bash scripts/package-native-macos.sh x86_64-apple-darwin
```

產物在 `native/target/<target>/release/bundle/`，包含同一應用程式內的桌寵與設定程式。將 `7paws.app` 放到 `/Applications` 後開啟，並開啟「輔助使用」與「輸入監控」；缺少權限時小貓會顯示提示。可手動執行 Actions 的 **Build native test bundles** 建置兩種架構的測試包，不發佈 Release。原生版仍需在 macOS 真機驗證權限、摸貓、拖曳、穿透、睡眠、音訊、提醒與 OBS 擷取；目前保留 Tauri 版作為對照。

舊版 Tauri 建置：

```bash
pnpm install
pnpm build
pnpm tauri:dev
```

安裝檔：

```bash
# Windows x64 NSIS
pnpm tauri:build

# macOS Intel / Apple Silicon
pnpm tauri build --target x86_64-apple-darwin
pnpm tauri build --target aarch64-apple-darwin

# Windows ARM64（在 Windows 上交叉編譯）
pnpm tauri build --target aarch64-pc-windows-msvc --bundles nsis

# Windows 7 SP1 x64 相容建置（獨立 target-win7，不改正常包）
pnpm tauri:win7
pnpm verify:win7
```

macOS 安裝檔必須在 macOS 上建置，Tauri 不支援從 Windows 交叉編譯。按架構建置的產物位於 `src-tauri/target/<target>/release/bundle/`。

Rust 程式碼檢查：

```bash
cd src-tauri
cargo check
```

## 專案結構

```text
.
├─ .github/workflows/   CI、手動建置與 tag 發佈
├─ native/              Windows 原生 Rust 工作區（Win32 / D3D11 / GPUI / WASAPI）
├─ src/                 前端入口、轉接層、毛色、音訊與樣式
├─ public/vendor/       three.js 與 3D 渲染器
├─ public/audio/        內建呼嚕與換班音訊（原生版於編譯時嵌入）
├─ src-tauri/           Tauri 視窗、全域輸入、設定、托盤與平台設定
├─ assets/              應用程式圖示源、備選圖示與 README logo
├─ index.html           小貓視窗骨架與啟動錯誤提示
├─ settings.html        獨立設定視窗
├─ LICENSE              MIT 授權
├─ README.md            简体中文 README
├─ README.en.md         English README
└─ README.zh-TW.md      繁體中文 README
```

## 瀏覽器預覽

```bash
pnpm dev
```

瀏覽器預覽沒有 Tauri 全域鉤子和原生視窗，鍵鼠動作不會觸發全域反應，設定只儲存在記憶體中。右鍵小貓會在新視窗開啟設定頁，也可直接造訪 `settings.html`。可用參數：

- `?demo=1`：自動輸入示範。
- `?localinput`：擷取目前視窗內的鍵盤與滾輪事件。
- `?previewCoat=tuxedo`：預覽指定毛色，可選 `tuxedo`、`orange`、`tabby`、`calico`、`siamese`、`black`、`white`、`blue`、`gray-white`、`orange-white`、`tortie`、`cream`、`silver`。

## 隱私與安全

- 7paws 讀取全域鍵盤和滑鼠輸入只是為了驅動小貓動作；不記錄、不儲存、不上傳按鍵內容。
- 隱私模式只傳送左右手動作提示，不顯示具體按鍵。
- 設定只寫入本機檔案；沒有帳號、遙測或分析。唯一的連網行為是使用者在設定視窗點擊「檢查更新」時存取 GitHub Releases API：只讀取最新版本號，不傳送任何本機資料，也不自動檢查。
- 設定路徑：Windows 為 `%APPDATA%\7paws\settings.json`，macOS 為 `~/Library/Application Support/7paws/settings.json`。

## 目前範圍

- 正式支援 Windows 10/11 x64 與 ARM64，macOS 10.15+ Intel 與 Apple Silicon。
- Windows 7 SP1 x64 提供非官方相容可攜版；Windows 8 與 Linux 暫未支援，後續版本優先考慮 X11 工作階段。
- macOS 以選單列圖示常駐，不顯示 Dock 圖示。
- 發佈包目前未簽章；macOS 26/27 上如果權限無法保持，需要 Developer ID 簽章與公證。
- 104 配置按標準全鍵盤排列，包含 F 區、導覽區、方向鍵和數字鍵盤。
- 98 配置保留 F 區與右側 Del/Ins/PgUp/PgDn 導覽島，數字鍵盤收在主鍵區右側，方向鍵嵌在主鍵區與數字鍵盤之間。

## 發佈

正式版本繼續按以下流程發佈：

1. 同步 `package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`native/Cargo.toml` 與 `native/Cargo.lock` 的版本號。
2. 推送 `vX.Y.Z` tag。
3. GitHub Actions 的 Release 工作流程同時建置舊版 Tauri 包、原生 Windows x64/ARM64 安裝檔與可攜包，以及原生 macOS Intel/Apple Silicon DMG/app zip，並發佈 Release，附 `SHA256SUMS.txt`。

獨立 GPUI 版本從本分支推送 `vX.Y.Z-gpui.N` 標籤，例如 `v0.6.0-gpui.1`；程式與各版本檔案保留數字版本 `X.Y.Z`，並在 `CHANGELOG.md` 新增完整標籤對應的小節。同一個 `release.yml` 只建置 Windows x64/ARM64 的 GPUI 安裝檔與可攜包，共四個包及 `SHA256SUMS.txt`，發佈為預發佈，不取代正式版的 Latest。

發版只走 tag 觸發的一次建置；不要先手動執行 “Build bundles” 再打 tag。手動建置工作流程只用於排障。

## 貢獻者

<a href="https://github.com/7wdn/7paws/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=7wdn/7paws&max=300&columns=15" alt="7paws 貢獻者" />
</a>

## 開源授權

[MIT](LICENSE)
