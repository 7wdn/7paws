export type Language = "en" | "zh-CN" | "zh-TW";

const en = {
  "app.settingsTitle": "7paws Settings",
  "app.reminderTitle": "7paws Reminder",

  "menu.checkUpdates": "Check for updates",
  "menu.githubRepo": "GitHub repository",
  "menu.closeSettings": "Close settings",
  "menu.appearance": "Appearance",
  "menu.myCats": "My cats",
  "menu.photoLocalHint": "Photos are sampled locally",
  "menu.catNamePlaceholder": "Name",
  "menu.slotFur": "Base",
  "menu.slotPatch": "Markings",
  "menu.slotAccent": "Third",
  "menu.slotEye": "Eyes",
  "menu.slotEye2": "Odd eye",
  "menu.pattern": "Pattern",
  "menu.noSpots": "No marks",
  "menu.spotsCount": "{count} marks",
  "menu.clearSpots": "Clear marks",
  "menu.pickFromPhoto": "Colors from photo",
  "menu.extractingColors": "Sampling…",
  "menu.colorsApplied": "Colors applied, tweak as needed",
  "menu.photoFailed": "Could not read this photo. Try another",
  "menu.coatCodePlaceholder": "Color code (paste, then import)",
  "menu.generateCode": "Generate code",
  "menu.importCode": "Import code",
  "menu.codeInvalid": "Invalid format",
  "menu.deleteCat": "Delete this cat",
  "menu.confirmDelete": "Click again to delete",
  "menu.addCat": "＋ New",
  "menu.colorValue": "Color value",

  "menu.mcpSection": "AI access (MCP)",
  "menu.mcpEnabled": "Allow AI access (MCP)",
  "menu.mcpToggleTitle": "When off, AI clients cannot change the pet over MCP",
  "menu.mcpClient": "MCP client",
  "menu.copy": "Copy",
  "menu.copied": "Copied",
  "menu.copyFailed": "Copy failed",
  "menu.mcpLocation": "Writes to {path}",
  "mcp.recommended": "Rec",

  "menu.scale": "Size",
  "menu.opacity": "Opacity",
  "menu.keyboard": "Keyboard",
  "menu.keyboardLayoutAria": "Keyboard layout",
  "menu.sleep": "Sleep after",
  "menu.sleepAria": "Sleep time",
  "sleep.minutes": "{count} min",
  "sleep.never": "Never",

  "menu.streamSection": "Live capture",
  "menu.greenScreen": "Green screen",
  "menu.greenScreenTitle": "Fills the pet window with a chroma-key background at 100% opacity for OBS window capture",
  "menu.captureBackground": "Key color",
  "menu.captureBackgroundAria": "Live capture background",

  "menu.leftMouse": "Mouse on left side",
  "menu.alwaysOnTop": "Always on top",
  "menu.alwaysOnTopTitle": "When off, other windows can cover the pet",
  "menu.lockThrough": "Lock mouse pass-through (Alt unlocks)",
  "menu.lockThroughTitle": "The whole window ignores the mouse; hold Alt to interact temporarily",
  "menu.showTray": "Show tray icon",
  "menu.autostart": "Launch at login",
  "menu.privacy": "Privacy mode",
  "menu.purrPet": "Purr when petted",
  "menu.purrSleep": "Purr in sleep",
  "menu.idleActions": "Idle actions",
  "menu.idleActionsTitle": "Random grooming, loafing or curling when idle; stops on input",
  "menu.showKeyLabels": "Show key letters",

  "menu.reminderSection": "Reminders",
  "menu.reminderEnabled": "Voice reminders",
  "menu.reminderText": "Text bubble",
  "menu.reminderTextTitle": "Shows a text bubble above the pet when a reminder fires",
  "menu.reminderContent": "Reminder text",
  "menu.reminderPlaceholder": "e.g. Time for water",
  "menu.reminderInterval": "Interval (minutes)",

  "menu.portableSection": "Portable",
  "menu.createShortcut": "Create desktop shortcut",
  "menu.shortcutHint": "Targets the current 7paws.exe",
  "menu.creatingShortcut": "Creating…",
  "menu.shortcutCreated": "Desktop shortcut created",
  "menu.gameSection": "Fullscreen games",
  "menu.runAsAdmin": "Run as administrator by default",
  "menu.restartAdmin": "Restart as administrator",
  "menu.awaitingElevation": "Waiting for permission…",
  "menu.elevationStarted": "Restart requested; confirm the UAC prompt",
  "menu.gameHint": "Only for games that run as administrator",

  "menu.language": "Language",
  "menu.languageAria": "Language",
  "language.auto": "Follow system",

  "menu.resetPosition": "Reset position",
  "menu.quit": "Quit",

  "layout.65": "65% compact",
  "layout.98": "98-key compact",
  "layout.104": "104-key full",

  "pattern.solid": "Solid",
  "pattern.bicolor": "Bicolor",
  "pattern.tabby": "Tabby",
  "pattern.calico": "Calico",

  "background.green": "Green screen",
  "background.blue": "Blue screen",
  "background.magenta": "Magenta screen",

  "update.goToRelease": "Open releases",
  "update.timeout": "Timed out. Check your network and retry",
  "update.network": "Network failed. Check your connection or proxy",
  "update.failed": "Check failed. Try again later",
  "update.serviceUnavailable": "Check failed: version service unavailable",
  "update.devPreview": "dev preview",
  "update.devPreviewTitle": "7paws dev preview",
  "update.newVersion": "New version {latest} (current {current})",
  "update.upToDate": "Up to date ({current})",

  "cat.defaultName": "My cat",
  "cat.importedName": "Imported cat",

  "coat.tuxedo": "Tuxedo",
  "coat.orange": "Orange tabby",
  "coat.tabby": "Tabby",
  "coat.calico": "Calico",
  "coat.siamese": "Siamese",
  "coat.black": "Black",
  "coat.white": "White",
  "coat.blue": "Blue-gray",
  "coat.gray-white": "Gray & white",
  "coat.orange-white": "Orange & white",
  "coat.tortie": "Tortoiseshell",
  "coat.cream": "Cream",
  "coat.silver": "Silver shaded",

  "main.stageLabel": "7paws desktop pet",
  "main.permNotice":
    "macOS requires Accessibility (shown as “Device Control & Data Access” on macOS 26/27) and Input Monitoring permissions: System Settings → Privacy & Security, tick 7paws, then quit and reopen the app.",

  "reminder.demoText": "Time to drink some water and stretch.",

  "tray.showPet": "Show pet",
  "tray.lockThrough": "Lock mouse pass-through (Alt unlocks)",
  "tray.settings": "Settings…",
  "tray.quit": "Quit",
} as const;

export type MessageKey = keyof typeof en;

const zhCN: Record<MessageKey, string> = {
  "app.settingsTitle": "7paws 设置",
  "app.reminderTitle": "7paws 提醒",

  "menu.checkUpdates": "检查更新",
  "menu.githubRepo": "GitHub 仓库",
  "menu.closeSettings": "关闭设置",
  "menu.appearance": "外观",
  "menu.myCats": "我的猫",
  "menu.photoLocalHint": "照片只在本机取色",
  "menu.catNamePlaceholder": "名字",
  "menu.slotFur": "主色",
  "menu.slotPatch": "花色",
  "menu.slotAccent": "第三色",
  "menu.slotEye": "眼睛",
  "menu.slotEye2": "异瞳",
  "menu.pattern": "花纹",
  "menu.noSpots": "暂无斑纹",
  "menu.spotsCount": "斑纹 {count} 处",
  "menu.clearSpots": "清除斑纹",
  "menu.pickFromPhoto": "从照片取色",
  "menu.extractingColors": "正在取色…",
  "menu.colorsApplied": "已取色，可继续微调",
  "menu.photoFailed": "这张照片读不出来，换一张试试",
  "menu.coatCodePlaceholder": "毛色码（粘贴后点导入）",
  "menu.generateCode": "生成毛色码",
  "menu.importCode": "导入毛色码",
  "menu.codeInvalid": "格式不对",
  "menu.deleteCat": "删除这只猫",
  "menu.confirmDelete": "再点一次确认删除",
  "menu.addCat": "＋ 新建",
  "menu.colorValue": "颜色值",

  "menu.mcpSection": "AI 接入（MCP）",
  "menu.mcpEnabled": "允许 AI 接入（MCP）",
  "menu.mcpToggleTitle": "关闭后 AI 客户端无法通过 MCP 修改小猫",
  "menu.mcpClient": "MCP 客户端",
  "menu.copy": "复制",
  "menu.copied": "已复制",
  "menu.copyFailed": "复制失败",
  "menu.mcpLocation": "写进 {path}",
  "mcp.recommended": "荐",

  "menu.scale": "大小",
  "menu.opacity": "透明度",
  "menu.keyboard": "键盘",
  "menu.keyboardLayoutAria": "键盘布局",
  "menu.sleep": "多久睡着",
  "menu.sleepAria": "睡眠时间",
  "sleep.minutes": "{count} 分钟",
  "sleep.never": "不睡",

  "menu.streamSection": "直播采集",
  "menu.greenScreen": "直播绿幕",
  "menu.greenScreenTitle": "开启后小猫窗口铺满抠像背景，按 100% 不透明度输出，供 OBS 窗口捕获",
  "menu.captureBackground": "抠像背景",
  "menu.captureBackgroundAria": "直播抠像背景",

  "menu.leftMouse": "鼠标在左手边",
  "menu.alwaysOnTop": "始终置顶",
  "menu.alwaysOnTopTitle": "关闭后小猫会被其他窗口盖住",
  "menu.lockThrough": "锁定鼠标穿透（Alt 解锁）",
  "menu.lockThroughTitle": "锁定后整窗穿透，按住 Alt 临时恢复鼠标操作",
  "menu.showTray": "显示托盘图标",
  "menu.autostart": "开机自启",
  "menu.privacy": "隐私模式",
  "menu.purrPet": "按住呼噜声",
  "menu.purrSleep": "自动睡眠呼噜声",
  "menu.idleActions": "闲置自由动作",
  "menu.idleActionsTitle": "闲置时随机舔毛、揣手或蜷缩，有输入时立即结束",
  "menu.showKeyLabels": "显示按键字母",

  "menu.reminderSection": "定时提醒",
  "menu.reminderEnabled": "开启语音提醒",
  "menu.reminderText": "文字提醒",
  "menu.reminderTextTitle": "提醒时在小猫上方弹出文字气泡",
  "menu.reminderContent": "提醒内容",
  "menu.reminderPlaceholder": "例如：该喝水了",
  "menu.reminderInterval": "间隔（分钟）",

  "menu.portableSection": "便携版",
  "menu.createShortcut": "创建桌面快捷方式",
  "menu.shortcutHint": "指向当前 7paws.exe",
  "menu.creatingShortcut": "正在创建…",
  "menu.shortcutCreated": "桌面快捷方式已创建",
  "menu.gameSection": "全屏游戏",
  "menu.runAsAdmin": "默认以管理员身份运行",
  "menu.restartAdmin": "以管理员身份重启",
  "menu.awaitingElevation": "正在等待权限确认…",
  "menu.elevationStarted": "已发起管理员重启请求，请在 UAC 中确认",
  "menu.gameHint": "仅用于以管理员身份运行的游戏",

  "menu.language": "语言",
  "menu.languageAria": "语言",
  "language.auto": "跟随系统",

  "menu.resetPosition": "回到右下角",
  "menu.quit": "退出",

  "layout.65": "65% 紧凑",
  "layout.98": "98 键紧凑",
  "layout.104": "104 键全尺寸",

  "pattern.solid": "纯色",
  "pattern.bicolor": "双色",
  "pattern.tabby": "虎斑",
  "pattern.calico": "三花",

  "background.green": "绿幕",
  "background.blue": "蓝幕",
  "background.magenta": "品红幕",

  "update.goToRelease": "前往发布页",
  "update.timeout": "检查超时，请检查网络后重试",
  "update.network": "网络连接失败，请检查网络或代理后重试",
  "update.failed": "检查失败，请稍后再试",
  "update.serviceUnavailable": "检查失败，版本服务暂时不可用",
  "update.devPreview": "开发预览",
  "update.devPreviewTitle": "7paws 开发预览",
  "update.newVersion": "发现新版本 {latest}（当前 {current}）",
  "update.upToDate": "已是最新版本（{current}）",

  "cat.defaultName": "我的猫",
  "cat.importedName": "导入的猫",

  "coat.tuxedo": "奶牛猫",
  "coat.orange": "橘猫",
  "coat.tabby": "狸花猫",
  "coat.calico": "三花猫",
  "coat.siamese": "暹罗猫",
  "coat.black": "黑猫",
  "coat.white": "白猫",
  "coat.blue": "蓝灰猫",
  "coat.gray-white": "灰白猫",
  "coat.orange-white": "橘白猫",
  "coat.tortie": "玳瑁猫",
  "coat.cream": "奶油猫",
  "coat.silver": "银渐层",

  "main.stageLabel": "7paws 桌面宠物预览",
  "main.permNotice":
    "macOS 需要「辅助功能」（macOS 26/27 显示为「设备控制与数据访问」）和「输入监控」权限：系统设置 → 隐私与安全性，勾选 7paws 后完全退出并重新打开应用。",

  "reminder.demoText": "该喝水啦，起来活动一下。",

  "tray.showPet": "显示小猫",
  "tray.lockThrough": "锁定鼠标穿透（Alt 解锁）",
  "tray.settings": "设置…",
  "tray.quit": "退出",
};

const zhTW: Record<MessageKey, string> = {
  "app.settingsTitle": "7paws 設定",
  "app.reminderTitle": "7paws 提醒",

  "menu.checkUpdates": "檢查更新",
  "menu.githubRepo": "GitHub 儲存庫",
  "menu.closeSettings": "關閉設定",
  "menu.appearance": "外觀",
  "menu.myCats": "我的貓",
  "menu.photoLocalHint": "照片只在本機取色",
  "menu.catNamePlaceholder": "名字",
  "menu.slotFur": "主色",
  "menu.slotPatch": "花色",
  "menu.slotAccent": "第三色",
  "menu.slotEye": "眼睛",
  "menu.slotEye2": "異瞳",
  "menu.pattern": "花紋",
  "menu.noSpots": "暫無斑紋",
  "menu.spotsCount": "斑紋 {count} 處",
  "menu.clearSpots": "清除斑紋",
  "menu.pickFromPhoto": "從照片取色",
  "menu.extractingColors": "正在取色…",
  "menu.colorsApplied": "已取色，可繼續微調",
  "menu.photoFailed": "這張照片讀不出來，換一張試試",
  "menu.coatCodePlaceholder": "毛色碼（貼上後點匯入）",
  "menu.generateCode": "產生毛色碼",
  "menu.importCode": "匯入毛色碼",
  "menu.codeInvalid": "格式不正確",
  "menu.deleteCat": "刪除這隻貓",
  "menu.confirmDelete": "再點一次確認刪除",
  "menu.addCat": "＋ 新增",
  "menu.colorValue": "顏色值",

  "menu.mcpSection": "AI 接入（MCP）",
  "menu.mcpEnabled": "允許 AI 接入（MCP）",
  "menu.mcpToggleTitle": "關閉後 AI 用戶端無法透過 MCP 修改小貓",
  "menu.mcpClient": "MCP 用戶端",
  "menu.copy": "複製",
  "menu.copied": "已複製",
  "menu.copyFailed": "複製失敗",
  "menu.mcpLocation": "寫進 {path}",
  "mcp.recommended": "薦",

  "menu.scale": "大小",
  "menu.opacity": "透明度",
  "menu.keyboard": "鍵盤",
  "menu.keyboardLayoutAria": "鍵盤配置",
  "menu.sleep": "多久睡著",
  "menu.sleepAria": "睡眠時間",
  "sleep.minutes": "{count} 分鐘",
  "sleep.never": "不睡",

  "menu.streamSection": "直播擷取",
  "menu.greenScreen": "直播綠幕",
  "menu.greenScreenTitle": "開啟後小貓視窗鋪滿去背背景，以 100% 不透明度輸出，供 OBS 視窗擷取",
  "menu.captureBackground": "去背背景",
  "menu.captureBackgroundAria": "直播去背背景",

  "menu.leftMouse": "滑鼠在左手邊",
  "menu.alwaysOnTop": "始終置頂",
  "menu.alwaysOnTopTitle": "關閉後小貓會被其他視窗蓋住",
  "menu.lockThrough": "鎖定滑鼠穿透（Alt 解鎖）",
  "menu.lockThroughTitle": "鎖定後整窗穿透，按住 Alt 暫時恢復滑鼠操作",
  "menu.showTray": "顯示托盤圖示",
  "menu.autostart": "開機自動啟動",
  "menu.privacy": "隱私模式",
  "menu.purrPet": "按住呼嚕聲",
  "menu.purrSleep": "自動睡眠呼嚕聲",
  "menu.idleActions": "閒置自由動作",
  "menu.idleActionsTitle": "閒置時隨機舔毛、揣手或蜷縮，有輸入時立即結束",
  "menu.showKeyLabels": "顯示按鍵字母",

  "menu.reminderSection": "定時提醒",
  "menu.reminderEnabled": "開啟語音提醒",
  "menu.reminderText": "文字提醒",
  "menu.reminderTextTitle": "提醒時在小貓上方彈出文字氣泡",
  "menu.reminderContent": "提醒內容",
  "menu.reminderPlaceholder": "例如：該喝水了",
  "menu.reminderInterval": "間隔（分鐘）",

  "menu.portableSection": "可攜版",
  "menu.createShortcut": "建立桌面捷徑",
  "menu.shortcutHint": "指向目前的 7paws.exe",
  "menu.creatingShortcut": "正在建立…",
  "menu.shortcutCreated": "桌面捷徑已建立",
  "menu.gameSection": "全螢幕遊戲",
  "menu.runAsAdmin": "預設以系統管理員身分執行",
  "menu.restartAdmin": "以系統管理員身分重新啟動",
  "menu.awaitingElevation": "正在等待權限確認…",
  "menu.elevationStarted": "已發起系統管理員重新啟動請求，請在 UAC 中確認",
  "menu.gameHint": "僅用於以系統管理員身分執行的遊戲",

  "menu.language": "語言",
  "menu.languageAria": "語言",
  "language.auto": "跟隨系統",

  "menu.resetPosition": "回到右下角",
  "menu.quit": "結束",

  "layout.65": "65% 緊湊",
  "layout.98": "98 鍵緊湊",
  "layout.104": "104 鍵全尺寸",

  "pattern.solid": "純色",
  "pattern.bicolor": "雙色",
  "pattern.tabby": "虎斑",
  "pattern.calico": "三花",

  "background.green": "綠幕",
  "background.blue": "藍幕",
  "background.magenta": "洋紅幕",

  "update.goToRelease": "前往發佈頁",
  "update.timeout": "檢查逾時，請檢查網路後重試",
  "update.network": "網路連線失敗，請檢查網路或代理後重試",
  "update.failed": "檢查失敗，請稍後再試",
  "update.serviceUnavailable": "檢查失敗，版本服務暫時無法使用",
  "update.devPreview": "開發預覽",
  "update.devPreviewTitle": "7paws 開發預覽",
  "update.newVersion": "發現新版本 {latest}（目前 {current}）",
  "update.upToDate": "已是最新版本（{current}）",

  "cat.defaultName": "我的貓",
  "cat.importedName": "匯入的貓",

  "coat.tuxedo": "乳牛貓",
  "coat.orange": "橘貓",
  "coat.tabby": "狸花貓",
  "coat.calico": "三花貓",
  "coat.siamese": "暹羅貓",
  "coat.black": "黑貓",
  "coat.white": "白貓",
  "coat.blue": "藍灰貓",
  "coat.gray-white": "灰白貓",
  "coat.orange-white": "橘白貓",
  "coat.tortie": "玳瑁貓",
  "coat.cream": "奶油貓",
  "coat.silver": "銀漸層",

  "main.stageLabel": "7paws 桌面寵物預覽",
  "main.permNotice":
    "macOS 需要「輔助使用」（macOS 26/27 顯示為「裝置控制與資料存取」）和「輸入監控」權限：系統設定 → 隱私權與安全性，勾選 7paws 後完全結束並重新開啟應用程式。",

  "reminder.demoText": "該喝水啦，起來活動一下。",

  "tray.showPet": "顯示小貓",
  "tray.lockThrough": "鎖定滑鼠穿透（Alt 解鎖）",
  "tray.settings": "設定…",
  "tray.quit": "結束",
};

const DICTS: Record<Language, Record<MessageKey, string>> = {
  en,
  "zh-CN": zhCN,
  "zh-TW": zhTW,
};

let active: Language = "en";

export function languageFromTag(tag: string | null | undefined): Language {
  const value = (tag ?? "").toLowerCase();
  if (value.startsWith("zh")) {
    if (
      value.includes("hant")
      || value.includes("-tw")
      || value.includes("_tw")
      || value.includes("-hk")
      || value.includes("_hk")
      || value.includes("-mo")
      || value.includes("_mo")
    ) {
      return "zh-TW";
    }
    return "zh-CN";
  }
  return "en";
}

export function resolveLanguage(setting: string | null | undefined): Language {
  if (setting === "en" || setting === "zh-CN" || setting === "zh-TW") return setting;
  return languageFromTag(typeof navigator === "undefined" ? "en" : navigator.language);
}

export function setLanguage(language: Language): void {
  active = language;
  document.documentElement.lang = language;
}

export function currentLanguage(): Language {
  return active;
}

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  let text: string = DICTS[active][key] ?? en[key] ?? key;
  if (params) {
    for (const [name, value] of Object.entries(params)) {
      text = text.replace(`{${name}}`, String(value));
    }
  }
  return text;
}

export function applyStaticI18n(root: ParentNode = document): void {
  root.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n as MessageKey);
  });
  root.querySelectorAll<HTMLElement>("[data-i18n-title]").forEach((el) => {
    el.title = t(el.dataset.i18nTitle as MessageKey);
  });
  root.querySelectorAll<HTMLElement>("[data-i18n-aria]").forEach((el) => {
    el.setAttribute("aria-label", t(el.dataset.i18nAria as MessageKey));
  });
  root.querySelectorAll<HTMLInputElement>("[data-i18n-placeholder]").forEach((el) => {
    el.placeholder = t(el.dataset.i18nPlaceholder as MessageKey);
  });
}
