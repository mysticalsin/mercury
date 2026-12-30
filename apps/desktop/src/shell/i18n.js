// 20-language interface localization + RTL support (Agently 0.1.63 parity).
// English remains the canonical fallback; Automatic follows navigator.language.

export const LANGUAGES = [
  { name: 'English', native: 'English', code: 'en', dir: 'ltr' },
  { name: 'Spanish', native: 'Español', code: 'es', dir: 'ltr' },
  { name: 'French', native: 'Français', code: 'fr', dir: 'ltr' },
  { name: 'German', native: 'Deutsch', code: 'de', dir: 'ltr' },
  { name: 'Portuguese (Brazil)', native: 'Português (Brasil)', code: 'pt-BR', dir: 'ltr' },
  { name: 'Italian', native: 'Italiano', code: 'it', dir: 'ltr' },
  { name: 'Dutch', native: 'Nederlands', code: 'nl', dir: 'ltr' },
  { name: 'Japanese', native: '日本語', code: 'ja', dir: 'ltr' },
  { name: 'Korean', native: '한국어', code: 'ko', dir: 'ltr' },
  { name: 'Chinese (Simplified)', native: '简体中文', code: 'zh-Hans', dir: 'ltr' },
  { name: 'Chinese (Traditional)', native: '繁體中文', code: 'zh-Hant', dir: 'ltr' },
  { name: 'Arabic', native: 'العربية', code: 'ar', dir: 'rtl' },
  { name: 'Hebrew', native: 'עברית', code: 'he', dir: 'rtl' },
  { name: 'Hindi', native: 'हिन्दी', code: 'hi', dir: 'ltr' },
  { name: 'Turkish', native: 'Türkçe', code: 'tr', dir: 'ltr' },
  { name: 'Russian', native: 'Русский', code: 'ru', dir: 'ltr' },
  { name: 'Ukrainian', native: 'Українська', code: 'uk', dir: 'ltr' },
  { name: 'Polish', native: 'Polski', code: 'pl', dir: 'ltr' },
  { name: 'Indonesian', native: 'Bahasa Indonesia', code: 'id', dir: 'ltr' },
  { name: 'Vietnamese', native: 'Tiếng Việt', code: 'vi', dir: 'ltr' },
]

const STRINGS = {
  Spanish: {
    Agents: 'Agentes', Canvas: 'Lienzo', Brain: 'Cerebro', Artifacts: 'Artefactos', Marketplace: 'Mercado',
    'Mercury mind': 'Mente Mercury', Settings: 'Configuración', 'Search or ask Mercury': 'Buscar o preguntar a Mercury',
    working: 'en curso', 'need you': 'te necesitan', 'Needs you': 'Te necesita', Profile: 'Perfil', Appearance: 'Apariencia',
    Notifications: 'Notificaciones', Devices: 'Dispositivos', Privacy: 'Privacidad', Vault: 'Bóveda',
    'Plans and keys': 'Planes y claves', 'How agents run': 'Ejecución de agentes', 'Connected agents': 'Agentes conectados',
    'Agent dock': 'Dock de agentes', Workspace: 'Espacio de trabajo', Billing: 'Facturación', Connections: 'Conexiones',
    Language: 'Idioma', Look: 'Aspecto', 'Colour and text': 'Color y texto', Undo: 'Deshacer', 'Report a bug': 'Reportar un error',
  },
  French: {
    Agents: 'Agents', Canvas: 'Canevas', Brain: 'Cerveau', Artifacts: 'Artefacts', Marketplace: 'Boutique',
    'Mercury mind': 'Esprit Mercury', Settings: 'Réglages', 'Search or ask Mercury': 'Rechercher ou demander à Mercury',
    working: 'en cours', 'need you': 'vous attendent', 'Needs you': 'À valider', Profile: 'Profil', Appearance: 'Apparence',
    Notifications: 'Notifications', Devices: 'Appareils', Privacy: 'Confidentialité', Vault: 'Coffre-fort',
    'Plans and keys': 'Forfaits et clés', 'How agents run': 'Exécution des agents', 'Connected agents': 'Agents connectés',
    'Agent dock': 'Dock des agents', Workspace: 'Espace de travail', Billing: 'Facturation', Connections: 'Connexions',
    Language: 'Langue', Look: 'Thème', 'Colour and text': 'Couleur et texte', Undo: 'Annuler', 'Report a bug': 'Signaler un bug',
  },
  German: {
    Agents: 'Agenten', Canvas: 'Canvas', Brain: 'Gehirn', Artifacts: 'Artefakte', Marketplace: 'Marktplatz',
    'Mercury mind': 'Mercury Mind', Settings: 'Einstellungen', 'Search or ask Mercury': 'Suchen oder Mercury fragen',
    working: 'aktiv', 'need you': 'brauchen dich', 'Needs you': 'Braucht dich', Profile: 'Profil', Appearance: 'Erscheinungsbild',
    Notifications: 'Mitteilungen', Devices: 'Geräte', Privacy: 'Datenschutz', Vault: 'Tresor',
    'Plans and keys': 'Tarife & Schlüssel', 'How agents run': 'Agenten-Ausführung', 'Connected agents': 'Verbundene Agenten',
    'Agent dock': 'Agenten-Dock', Workspace: 'Arbeitsbereich', Billing: 'Abrechnung', Connections: 'Verbindungen',
    Language: 'Sprache', Look: 'Darstellung', 'Colour and text': 'Farbe und Text', Undo: 'Rückgängig', 'Report a bug': 'Fehler melden',
  },
  'Portuguese (Brazil)': {
    Agents: 'Agentes', Canvas: 'Canvas', Brain: 'Cérebro', Artifacts: 'Artefatos', Marketplace: 'Marketplace',
    'Mercury mind': 'Mente Mercury', Settings: 'Configurações', 'Search or ask Mercury': 'Pesquisar ou perguntar ao Mercury',
    working: 'trabalhando', 'need you': 'precisam de você', 'Needs you': 'Precisa de você', Profile: 'Perfil', Appearance: 'Aparência',
    Notifications: 'Notificações', Devices: 'Dispositivos', Privacy: 'Privacidade', Vault: 'Cofre',
    'Plans and keys': 'Planos e chaves', 'How agents run': 'Como agentes rodam', 'Connected agents': 'Agentes conectados',
    'Agent dock': 'Dock de agentes', Workspace: 'Espaço de trabalho', Billing: 'Faturamento', Connections: 'Conexões',
    Language: 'Idioma', Look: 'Visual', 'Colour and text': 'Cor e texto', Undo: 'Desfazer', 'Report a bug': 'Relatar um erro',
  },
  Italian: {
    Agents: 'Agenti', Canvas: 'Canvas', Brain: 'Cervello', Artifacts: 'Artefatti', Marketplace: 'Marketplace',
    'Mercury mind': 'Mente Mercury', Settings: 'Impostazioni', 'Search or ask Mercury': 'Cerca o chiedi a Mercury',
    working: 'in corso', 'need you': 'richiedono attenzione', 'Needs you': 'Richiede attenzione', Profile: 'Profilo', Appearance: 'Aspetto',
    Notifications: 'Notifiche', Devices: 'Dispositivi', Privacy: 'Privacy', Vault: 'Cassaforte',
    'Plans and keys': 'Piani e chiavi', 'How agents run': 'Esecuzione agenti', 'Connected agents': 'Agenti connessi',
    'Agent dock': 'Dock agenti', Workspace: 'Area di lavoro', Billing: 'Fatturazione', Connections: 'Connessioni',
    Language: 'Lingua', Look: 'Aspetto', 'Colour and text': 'Colore e testo', Undo: 'Annulla', 'Report a bug': 'Segnala un bug',
  },
  Dutch: {
    Agents: 'Agenten', Canvas: 'Canvas', Brain: 'Brein', Artifacts: 'Artefacten', Marketplace: 'Marktplaats',
    'Mercury mind': 'Mercury Mind', Settings: 'Instellingen', 'Search or ask Mercury': 'Zoek of vraag Mercury',
    working: 'bezig', 'need you': 'hebben je nodig', 'Needs you': 'Heeft je nodig', Profile: 'Profiel', Appearance: 'Weergave',
    Notifications: 'Meldingen', Devices: 'Apparaten', Privacy: 'Privacy', Vault: 'Kluis',
    'Plans and keys': 'Abonnementen en sleutels', 'How agents run': 'Uitvoering van agenten', 'Connected agents': 'Gekoppelde agenten',
    'Agent dock': 'Agent-dock', Workspace: 'Werkruimte', Billing: 'Facturering', Connections: 'Verbindingen',
    Language: 'Taal', Look: 'Uiterlijk', 'Colour and text': 'Kleur en tekst', Undo: 'Ongedaan maken', 'Report a bug': 'Bug melden',
  },
  Japanese: {
    Agents: 'エージェント', Canvas: 'キャンバス', Brain: 'ブレイン', Artifacts: 'アーティファクト', Marketplace: 'マーケットプレイス',
    'Mercury mind': 'Mercury マインド', Settings: '設定', 'Search or ask Mercury': '検索または Mercury に質問',
    working: '実行中', 'need you': '件の確認待ち', 'Needs you': '確認待ち', Profile: 'プロフィール', Appearance: '外観',
    Notifications: '通知', Devices: 'デバイス', Privacy: 'プライバシー', Vault: 'シークレット保管庫',
    'Plans and keys': 'プランとキー', 'How agents run': 'エージェントの動作', 'Connected agents': '接続済みエージェント',
    'Agent dock': 'エージェントドック', Workspace: 'ワークスペース', Billing: '請求', Connections: '連携',
    Language: '言語', Look: 'テーマ', 'Colour and text': 'カラーとテキスト', Undo: '元に戻す', 'Report a bug': 'バグを報告',
  },
  Korean: {
    Agents: '에이전트', Canvas: '캔버스', Brain: '브레인', Artifacts: '아티팩트', Marketplace: '마켓플레이스',
    'Mercury mind': 'Mercury 마인드', Settings: '설정', 'Search or ask Mercury': '검색 또는 Mercury에게 질문',
    working: '작업 중', 'need you': '건 확인 필요', 'Needs you': '확인 필요', Profile: '프로필', Appearance: '화면 스타일',
    Notifications: '알림', Devices: '기기', Privacy: '개인정보 보호', Vault: '보안 금고',
    'Plans and keys': '플랜 및 키', 'How agents run': '에이전트 실행', 'Connected agents': '연결된 에이전트',
    'Agent dock': '에이전트 독', Workspace: '워크스페이스', Billing: '결제', Connections: '연결',
    Language: '언어', Look: '테마', 'Colour and text': '색상 및 텍스트', Undo: '실행 취소', 'Report a bug': '버그 신고',
  },
  'Chinese (Simplified)': {
    Agents: '智能体', Canvas: '画布', Brain: '大脑', Artifacts: '产物', Marketplace: '市场',
    'Mercury mind': 'Mercury 思维', Settings: '设置', 'Search or ask Mercury': '搜索或询问 Mercury',
    working: '运行中', 'need you': '项待处理', 'Needs you': '需要你处理', Profile: '个人资料', Appearance: '外观',
    Notifications: '通知', Devices: '设备', Privacy: '隐私', Vault: '密钥库',
    'Plans and keys': '套餐与密钥', 'How agents run': '智能体运行方式', 'Connected agents': '已连接智能体',
    'Agent dock': '智能体停靠栏', Workspace: '工作区', Billing: '账单', Connections: '连接',
    Language: '语言', Look: '主题', 'Colour and text': '颜色与文字', Undo: '撤销', 'Report a bug': '反馈问题',
  },
  'Chinese (Traditional)': {
    Agents: '智慧體', Canvas: '畫布', Brain: '大腦', Artifacts: '產物', Marketplace: '市集',
    'Mercury mind': 'Mercury 思維', Settings: '設定', 'Search or ask Mercury': '搜尋或詢問 Mercury',
    working: '執行中', 'need you': '項待處理', 'Needs you': '需要你處理', Profile: '個人資料', Appearance: '外觀',
    Notifications: '通知', Devices: '裝置', Privacy: '隱私', Vault: '金鑰庫',
    'Plans and keys': '方案與金鑰', 'How agents run': '智慧體執行方式', 'Connected agents': '已連線智慧體',
    'Agent dock': '智慧體停靠列', Workspace: '工作區', Billing: '帳單', Connections: '連線',
    Language: '語言', Look: '主題', 'Colour and text': '顏色與文字', Undo: '復原', 'Report a bug': '回報問題',
  },
  Arabic: {
    Agents: 'الوكلاء', Canvas: 'اللوحة', Brain: 'العقل', Artifacts: 'الملفات', Marketplace: 'المتجر',
    'Mercury mind': 'عقل Mercury', Settings: 'الإعدادات', 'Search or ask Mercury': 'ابحث أو اسأل Mercury',
    working: 'قيد العمل', 'need you': 'بانتظارك', 'Needs you': 'يحتاج موافقتك', Profile: 'الملف الشخصي', Appearance: 'المظهر',
    Notifications: 'الإشعارات', Devices: 'الأجهزة', Privacy: 'الخصوصية', Vault: 'الخزينة',
    'Plans and keys': 'الخطط والمفاتيح', 'How agents run': 'تشغيل الوكلاء', 'Connected agents': 'الوكلاء المتصلون',
    'Agent dock': 'شريط الوكلاء', Workspace: 'مساحة العمل', Billing: 'الفوترة', Connections: 'الاتصالات',
    Language: 'اللغة', Look: 'السمة', 'Colour and text': 'اللون والنص', Undo: 'تراجع', 'Report a bug': 'الإبلاغ عن خطأ',
  },
  Hebrew: {
    Agents: 'סוכנים', Canvas: 'קנבס', Brain: 'מוח', Artifacts: 'קבצים', Marketplace: 'חנות',
    'Mercury mind': 'Mercury Mind', Settings: 'הגדרות', 'Search or ask Mercury': 'חפש או שאל את Mercury',
    working: 'פועלים', 'need you': 'ממתינים לך', 'Needs you': 'ממתין לך', Profile: 'פרופיל', Appearance: 'מראה',
    Notifications: 'התראות', Devices: 'מכשירים', Privacy: 'פרטיות', Vault: 'כספת',
    'Plans and keys': 'תוכניות ומפתחות', 'How agents run': 'הרצת סוכנים', 'Connected agents': 'סוכנים מחוברים',
    'Agent dock': 'סרגל סוכנים', Workspace: 'סביבת עבודה', Billing: 'חיוב', Connections: 'חיבורים',
    Language: 'שפה', Look: 'ערכת נושא', 'Colour and text': 'צבע וטקסט', Undo: 'ביטול', 'Report a bug': 'דווח על באג',
  },
  Hindi: {
    Agents: 'एजेंट', Canvas: 'कैनवास', Brain: 'ब्रेन', Artifacts: 'फ़ाइलें', Marketplace: 'मार्केटप्लेस',
    'Mercury mind': 'Mercury माइंड', Settings: 'सेटिंग्स', 'Search or ask Mercury': 'खोजें या Mercury से पूछें',
    working: 'सक्रिय', 'need you': 'आपके लिए लंबित', 'Needs you': 'आपकी ज़रूरत', Profile: 'प्रोफ़ाइल', Appearance: 'दिखावट',
    Notifications: 'सूचनाएं', Devices: 'डिवाइस', Privacy: 'गोपनीयता', Vault: 'वॉल्ट',
    'Plans and keys': 'प्लान और कुंजियाँ', 'How agents run': 'एजेंट कैसे चलते हैं', 'Connected agents': 'कनेक्टेड एजेंट',
    'Agent dock': 'एजेंट डॉक', Workspace: 'वर्कस्पेस', Billing: 'बिलिंग', Connections: 'कनेक्शन',
    Language: 'भाषा', Look: 'थीम', 'Colour and text': 'रंग और टेक्स्ट', Undo: 'पूर्ववत करें', 'Report a bug': 'बग रिपोर्ट करें',
  },
  Turkish: {
    Agents: 'Ajanlar', Canvas: 'Tuval', Brain: 'Beyin', Artifacts: 'Dosyalar', Marketplace: 'Mağaza',
    'Mercury mind': 'Mercury Zihin', Settings: 'Ayarlar', 'Search or ask Mercury': 'Ara veya Mercury’ye sor',
    working: 'çalışıyor', 'need you': 'onay bekliyor', 'Needs you': 'Onay bekliyor', Profile: 'Profil', Appearance: 'Görünüm',
    Notifications: 'Bildirimler', Devices: 'Cihazlar', Privacy: 'Gizlilik', Vault: 'Kasa',
    'Plans and keys': 'Planlar ve anahtarlar', 'How agents run': 'Ajan çalışması', 'Connected agents': 'Bağlı ajanlar',
    'Agent dock': 'Ajan çubuğu', Workspace: 'Çalışma alanı', Billing: 'Faturalandırma', Connections: 'Bağlantılar',
    Language: 'Dil', Look: 'Tema', 'Colour and text': 'Renk ve metin', Undo: 'Geri al', 'Report a bug': 'Hata bildir',
  },
  Russian: {
    Agents: 'Агенты', Canvas: 'Холст', Brain: 'Мозг', Artifacts: 'Артефакты', Marketplace: 'Магазин',
    'Mercury mind': 'Разум Mercury', Settings: 'Настройки', 'Search or ask Mercury': 'Найти или спросить Mercury',
    working: 'в работе', 'need you': 'ждут вас', 'Needs you': 'Требует внимания', Profile: 'Профиль', Appearance: 'Внешний вид',
    Notifications: 'Уведомления', Devices: 'Устройства', Privacy: 'Конфиденциальность', Vault: 'Хранилище',
    'Plans and keys': 'Планы и ключи', 'How agents run': 'Работа агентов', 'Connected agents': 'Подключённые агенты',
    'Agent dock': 'Док агентов', Workspace: 'Рабочее пространство', Billing: 'Оплата', Connections: 'Подключения',
    Language: 'Язык', Look: 'Тема', 'Colour and text': 'Цвет и текст', Undo: 'Отменить', 'Report a bug': 'Сообщить об ошибке',
  },
  Ukrainian: {
    Agents: 'Агенти', Canvas: 'Полотно', Brain: 'Мозок', Artifacts: 'Артефакти', Marketplace: 'Маркетплейс',
    'Mercury mind': 'Розум Mercury', Settings: 'Налаштування', 'Search or ask Mercury': 'Пошук або запитати Mercury',
    working: 'у роботі', 'need you': 'чекають на вас', 'Needs you': 'Потребує уваги', Profile: 'Профіль', Appearance: 'Вигляд',
    Notifications: 'Сповіщення', Devices: 'Пристрої', Privacy: 'Приватність', Vault: 'Сховище',
    'Plans and keys': 'Плани та ключі', 'How agents run': 'Робота агентів', 'Connected agents': 'Підключені агенти',
    'Agent dock': 'Док агентів', Workspace: 'Робочий простір', Billing: 'Оплата', Connections: 'Підключення',
    Language: 'Мова', Look: 'Тема', 'Colour and text': 'Колір і текст', Undo: 'Скасувати', 'Report a bug': 'Повідомити про помилку',
  },
  Polish: {
    Agents: 'Agenci', Canvas: 'Kanwa', Brain: 'Mózg', Artifacts: 'Artefakty', Marketplace: 'Sklep',
    'Mercury mind': 'Umysł Mercury', Settings: 'Ustawienia', 'Search or ask Mercury': 'Szukaj lub zapytaj Mercury',
    working: 'pracuje', 'need you': 'czeka na Ciebie', 'Needs you': 'Wymaga uwagi', Profile: 'Profil', Appearance: 'Wygląd',
    Notifications: 'Powiadomienia', Devices: 'Urządzenia', Privacy: 'Prywatność', Vault: 'Sejf',
    'Plans and keys': 'Plany i klucze', 'How agents run': 'Działanie agentów', 'Connected agents': 'Połączeni agenci',
    'Agent dock': 'Dok agentów', Workspace: 'Obszar roboczy', Billing: 'Rozliczenia', Connections: 'Połączenia',
    Language: 'Język', Look: 'Motyw', 'Colour and text': 'Kolor i tekst', Undo: 'Cofnij', 'Report a bug': 'Zgłoś błąd',
  },
  Indonesian: {
    Agents: 'Agen', Canvas: 'Kanvas', Brain: 'Otak', Artifacts: 'Artefak', Marketplace: 'Pasar',
    'Mercury mind': 'Pikiran Mercury', Settings: 'Pengaturan', 'Search or ask Mercury': 'Cari atau tanya Mercury',
    working: 'bekerja', 'need you': 'perlu tindakan', 'Needs you': 'Perlu Anda', Profile: 'Profil', Appearance: 'Tampilan',
    Notifications: 'Notifikasi', Devices: 'Perangkat', Privacy: 'Privasi', Vault: 'Brankas',
    'Plans and keys': 'Paket & kunci', 'How agents run': 'Cara agen berjalan', 'Connected agents': 'Agen terhubung',
    'Agent dock': 'Dock agen', Workspace: 'Ruang kerja', Billing: 'Tagihan', Connections: 'Koneksi',
    Language: 'Bahasa', Look: 'Tema', 'Colour and text': 'Warna dan teks', Undo: 'Urungkan', 'Report a bug': 'Laporkan bug',
  },
  Vietnamese: {
    Agents: 'Tác nhân', Canvas: 'Bảng vẽ', Brain: 'Bộ não', Artifacts: 'Tệp tạo ra', Marketplace: 'Cửa hàng',
    'Mercury mind': 'Tâm trí Mercury', Settings: 'Cài đặt', 'Search or ask Mercury': 'Tìm kiếm hoặc hỏi Mercury',
    working: 'đang chạy', 'need you': 'cần bạn xem', 'Needs you': 'Cần bạn xem', Profile: 'Hồ sơ', Appearance: 'Giao diện',
    Notifications: 'Thông báo', Devices: 'Thiết bị', Privacy: 'Quyền riêng tư', Vault: 'Kho bí mật',
    'Plans and keys': 'Gói & khóa', 'How agents run': 'Cách tác nhân chạy', 'Connected agents': 'Tác nhân đã kết nối',
    'Agent dock': 'Thanh tác nhân', Workspace: 'Không gian làm việc', Billing: 'Thanh toán', Connections: 'Kết nối',
    Language: 'Ngôn ngữ', Look: 'Chủ đề', 'Colour and text': 'Màu sắc & chữ', Undo: 'Hoàn tác', 'Report a bug': 'Báo lỗi',
  },
}

let activePref = 'English'

export function detectSystemLanguage() {
  const raw = (typeof navigator !== 'undefined' && navigator.language) || 'en'
  const lower = raw.toLowerCase()
  if (lower.startsWith('zh-tw') || lower.startsWith('zh-hk') || lower.startsWith('zh-hant')) {
    return LANGUAGES.find(l => l.name === 'Chinese (Traditional)')
  }
  if (lower.startsWith('zh')) return LANGUAGES.find(l => l.name === 'Chinese (Simplified)')
  const base = lower.split('-')[0]
  return LANGUAGES.find(l => l.code.toLowerCase() === lower || l.code.toLowerCase().split('-')[0] === base) || LANGUAGES[0]
}

export function resolveLanguage(pref = activePref) {
  if (!pref || pref === 'Automatic') return detectSystemLanguage()
  return LANGUAGES.find(l => l.name === pref) || LANGUAGES[0]
}

export function applyLanguage(pref = 'English') {
  activePref = pref || 'English'
  const meta = resolveLanguage(activePref)
  const html = document.documentElement
  html.lang = meta.code
  html.dir = meta.dir
  html.dataset.lang = meta.name
  return meta
}

export function languageLabel(pref = activePref) {
  const meta = resolveLanguage(pref)
  return (!pref || pref === 'Automatic') ? `Automatic · ${meta.native}` : `${meta.name} · ${meta.native}`
}

// Names that changed after the tables were written.
const SAME = { 'Color and text': 'Colour and text', 'Report a problem': 'Report a bug' }

export function t(key, pref = activePref) {
  const meta = resolveLanguage(pref)
  if (meta.name === 'English') return key
  const table = STRINGS[meta.name]
  return table?.[key] || table?.[SAME[key]] || key
}
