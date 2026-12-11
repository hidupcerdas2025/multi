import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react"
import { getVersion } from "@tauri-apps/api/app"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { open as openFolderDialog, save as saveFileDialog } from "@tauri-apps/plugin-dialog"
import { PhysicalSize } from "@tauri-apps/api/dpi"
import { relaunch } from "@tauri-apps/plugin-process"
import { check, type Update } from "@tauri-apps/plugin-updater"
import packageJson from "../package.json"
import { loadAccounts, saveAccounts } from "./services/account-store"
import { loadServices, saveServices, type CustomService } from "./services/service-store"
import { AGENT_INSTRUCTIONS, AGENT_INSTRUCTIONS_EN } from "./agentInstructions"

type WarmupEntry = { account_id: string; status: string; at: number }
type QuarantineRef = { account_id: string }

type Account = {
  id: string
  name: string
  email: string | null
  avatarUrl: string | null
  avatar: string
  favorite: boolean
  order: number
  url?: string
  engine?: string
}
// Ganti dengan link toko utama Anda (ini dipakai di halaman login awal)
const LICENSE_PURCHASE_URL = "https://lynk.id/toko_anda" 
const FLOW_TOOL_URL = "https://flow.google.com/shared/tool/eb8d7c8d-abe7-4819-a9ee-45f046f7d68d"

const TELEGRAM_CHANNEL_URL = ""
const APP_VERSION = packageJson.version
type LicenseState = { plan: string; status: string; expires_at: string | null; lifetime: boolean; last_validated_at: string; device_id: string }
const licensePlanLabel = (plan: string) => ({ five_minutes: "5 Minutes", one_day: "1 Day", seven_days: "7 Days", thirty_days: "30 Days", one_year: "1 Year", lifetime: "Lifetime" }[plan] || plan)
const licenseStatusLabel = (status: string) => status ? status.replace(/_/g, " ").replace(/\b\w/g, (letter) => letter.toUpperCase()) : "Unavailable"
const licenseExpiryLabel = (state: LicenseState | null) => state?.lifetime ? "Lifetime" : state?.expires_at ? new Date(state.expires_at).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" }) : "—"

const starter: Account[] = [
  {
    id: "main",
    name: "Flow Main",
    email: null,
    avatarUrl: "/google-flow.png",
    avatar: "YK",
    favorite: true,
    order: 0,
  },
  {
    id: "client",
    name: "Client A",
    email: null,
    avatarUrl: "/google-flow.png",
    avatar: "CA",
    favorite: false,
    order: 1,
  },
  {
    id: "backup",
    name: "Backup",
    email: null,
    avatarUrl: "/google-flow.png",
    avatar: "B",
    favorite: false,
    order: 2,
  },
]

export default function App() {
  // --- KONFIGURASI DINAMIS DARI INTERNET ---
  const [appConfig, setAppConfig] = useState({
    websiteUrl: "https://akariu.my.id",
    plans: [
      {
        name: "5 Days Trial",
        originalPrice: "Rp20.000",
        price: "Gratis",
        description: "Try AkariuMulti for 5 days completely free",
        buttonText: "Get Trial License",
        url: "http://lynk.id/akariu/x0o7833nq5lx"
      },
      {
        name: "1 Year",
        originalPrice: "Rp150.000",
        price: "Rp49.000",
        description: "AkariuMulti access for 1 year",
        buttonText: "Buy License",
        url: "http://lynk.id/akariu/vdoe4l50mdno"
      }
    ]
  })

// Efek untuk mendownload harga terbaru setiap aplikasi dibuka
  useEffect(() => {
    // 1. Masukkan URL asli config.json Anda
    const configUrl = "https://zajcmfjcopgocxfkzlzw.supabase.co/storage/v1/object/public/akariumulti%20v1.6/config.json";
    
    // 2. Tambahkan angka waktu acak di belakang URL agar sistem mengira ini file baru (Mencegah Cache)
    const urlAntiCache = `${configUrl}?t=${new Date().getTime()}`;

    // 3. Tarik datanya dengan perintah dilarang nyimpan cache (no-store)
    fetch(urlAntiCache, { cache: "no-store" })
      .then(res => res.json())
      .then(data => {
        if (data && data.plans) {
          setAppConfig(data);
        }
      })
      .catch(err => console.log("Gagal memuat harga terbaru, menggunakan harga offline.", err));
  }, []);
  // ------------------------------------------
  const [licensed, setLicensed] = useState(false)
  const [licenseChecking, setLicenseChecking] = useState(true)
  const [licenseError, setLicenseError] = useState("")
  const [licenseState, setLicenseState] = useState<LicenseState | null>(null)
  // Gerbang Otomasi AI: plan berbayar membuka, plan trial mengunci
  // (cerminan aturan Rust license_store::automation_unlocked).
  const automationUnlocked = !!licenseState && !licenseState.plan.toLowerCase().includes("trial")
  const [deviceId, setDeviceId] = useState("")
  const [key, setKey] = useState("")
  const [accounts, setAccounts] = useState<Account[]>([])
  const [accountsLoaded, setAccountsLoaded] = useState(false)
  // State untuk Custom Services
  const [customServices, setCustomServices] = useState<CustomService[]>([])
  const [servicesLoaded, setServicesLoaded] = useState(false)
  const [addServiceOpen, setAddServiceOpen] = useState(false)
  const [newServiceName, setNewServiceName] = useState("")
  const [newServiceUrl, setNewServiceUrl] = useState("")
  const [addServiceError, setAddServiceError] = useState("")
  const [profile, setProfile] = useState<{
    name: string
    avatar: string | null
  }>(() => {
    try {
      return JSON.parse(
        localStorage.getItem("akariumulti-profile") ||
          '{"name":"AkariuMulti","avatar":null}'
      )
    } catch {
      return { name: "AkariuMulti", avatar: null }
    }
  })
  const [query, setQuery] = useState("")
const [view, setView] = useState<string>("accounts")
  const [active, setActive] = useState<Account | null>(null)
  const [fullView, setFullView] = useState(false)
  const [navigatorOpen, setNavigatorOpen] = useState(false)
  const [dialog, setDialog] = useState<Account | null>(null)
  const [menu, setMenu] = useState<string | null>(null)
  
  // BAGIAN PERBAIKAN 1: Variabel newAccountName dikembalikan
  const [addAccountOpen, setAddAccountOpen] = useState(false)
  const [warmupList, setWarmupList] = useState<WarmupEntry[]>([])
  const [flowQuarantine, setFlowQuarantine] = useState<QuarantineRef[]>([])
  const [flowCredits, setFlowCredits] = useState<CreditEntry[]>([])
  const refreshWarmup = async () => {
    try { setWarmupList(await invoke<WarmupEntry[]>("get_warmup_list")) } catch { /* abaikan */ }
    try { setFlowQuarantine(await invoke<QuarantineRef[]>("get_quarantine_list")) } catch { /* abaikan */ }
    try { setFlowCredits(await invoke<CreditEntry[]>("get_credits_list")) } catch { /* abaikan */ }
  }
  useEffect(() => { if (view === "flow-accounts") void refreshWarmup() }, [view])
  const handleWarmup = async (id: string, status: string) => {
    try { await invoke("set_account_warmup", { accountId: id, status }) } catch { /* abaikan */ }
    void refreshWarmup()
  }
  const [newAccountName, setNewAccountName] = useState("") 
  const [newAccountUrl, setNewAccountUrl] = useState("https://flow.google")
  const [newAccountEngine, setNewAccountEngine] = useState("auto")
  const [addAccountError, setAddAccountError] = useState("")
  // ========================================================
  
  const [draggingId, setDraggingId] = useState<string | null>(null)
  const [dragPoint, setDragPoint] = useState({ x: 0, y: 0 })
  const [dragOffset, setDragOffset] = useState({ x: 0, y: 0 })
  const [dragTargetId, setDragTargetId] = useState<string | null>(null)
  const [dragPreviewIds, setDragPreviewIds] = useState<string[] | null>(null)
useEffect(() => { 
    void (async () => { 
      try { 
        setLicenseChecking(true);
        
        // Panggil backend Rust untuk mengecek dan memvalidasi lisensi
        try {
          // Jika Anda belum menggunakan Keygen/API nyata, validasi ini akan gagal
          // dan otomatis melempar ke blok "catch", membuat licensed = false
          const state = await invoke<LicenseState>("validate_license");
          setLicenseState(state);
          setLicensed(true);
        } catch (err) {
          console.warn("Status Lisensi: Belum Aktif / Invalid", err);
          setLicensed(false);
        } finally {
          setLicenseChecking(false);
        }

        await invoke("expand_main_window"); 
        const w = getCurrentWindow(); 
        await w.show(); 
        await w.setFocus(); 
      } catch (error) { 
        console.error(error);
      } 
    })() 
  }, [])
  const dragSourceRef = useRef<HTMLElement | null>(null)
  const dragPointerIdRef = useRef<number | null>(null)
  const dragSourceIdRef = useRef<string | null>(null)
  const dragTargetIdRef = useRef<string | null>(null)
  const dragInsertAfterRef = useRef(false)
  const handleRename = (a: Account) => {
    const n = prompt("Rename account", a.name)
    if (n)
      setAccounts(accounts.map((x) => (x.id === a.id ? { ...x, name: n } : x)))
    setMenu(null)
  }
  const handleDelete = (a: Account) => {
    setDialog(a)
    setMenu(null)
  }
  const confirmDelete = async () => {
    if (!dialog) return
    const removing = dialog
    try {
      const profileCleaned = await invoke<boolean>("remove_google_flow_account", {
        accountId: removing.id,
      })
      setAccounts((current) => current.filter((account) => account.id !== removing.id))
      if (active?.id === removing.id) {
        setActive(null)
        setFullView(false)
        setNavigatorOpen(false)
        setView("accounts")
      }
      if (!profileCleaned) console.warn("Account removed; profile cleanup is pending")
      setDialog(null)
    } catch (error) {
      console.error("Unable to remove account", error)
    }
  }
  const handleToggleFavorite = (a: Account) => {
    setAccounts(
      accounts.map((x) => (x.id === a.id ? { ...x, favorite: !x.favorite } : x))
    )
    setMenu(null)
  }
  const handleAddAccount = () => {
    setNewAccountName("")
    setNewAccountEngine("auto")
    setAddAccountError("")
    setAddAccountOpen(true)
  }
  const createService = () => {
    const name = newServiceName.trim()
    let url = newServiceUrl.trim()
    
    if (!name) { setAddServiceError("Please enter a web name."); return }
    if (!url) { setAddServiceError("Please enter a URL."); return }
    
    // Otomatis tambahkan https:// jika user lupa mengetiknya
    if (!url.startsWith("http://") && !url.startsWith("https://")) {
      url = "https://" + url;
    }

    const newService: CustomService = {
      id: crypto.randomUUID(),
      name,
      url,
    }
    setCustomServices([...customServices, newService])
    setAddServiceOpen(false)
    setNewServiceName("")
    setNewServiceUrl("")
  }

  const deleteService = (id: string, name: string) => {
    if (confirm(`Apakah Anda yakin ingin menghapus web custom "${name}"? Akun yang menggunakan web ini tidak akan terhapus, tapi menu ini akan hilang dari Sidebar.`)) {
      setCustomServices(customServices.filter(s => s.id !== id))
      if (view === `custom-${id}`) setView("accounts")
    }
  }
const createAccount = () => {
    const name = newAccountName.trim()
    if (!name) {
      setAddAccountError("Please enter an account name.")
      return
    }
    if (name.length > 80) {
      setAddAccountError("Account name must be 80 characters or fewer.")
      return
    }
    
// MENENTUKAN LOGO BERDASARKAN URL YANG DIPILIH
    let determinedAvatarUrl = "/google-flow.png";
    if (newAccountUrl.includes("claude.ai")) {
      determinedAvatarUrl = "/claude.png";
    } else if (customServices.some(s => s.url === newAccountUrl)) {
      // Jika url-nya adalah custom web, gunakan custom.png
      determinedAvatarUrl = "/custom.png"; 
    }

    const a: Account = {
      id: crypto.randomUUID(),
      name,
      email: null,
      avatarUrl: determinedAvatarUrl,
      avatar: "NF",
      favorite: false,
      order: accounts.length,
      url: newAccountUrl,
      // Pilihan mesin tampilan dari dialog menang; "auto" menebak
      // dari URL (keluarga Docs/Vids tidak bisa dimuat WebView wry
      // karena tabrakan 'ipc', jadi masuk jendela WebView2 bersih).
      engine:
        newAccountEngine === "clean"
          ? "clean"
          : newAccountEngine === "tauri"
            ? "tauri"
            : newAccountUrl.includes("docs.google.com") ||
                newAccountUrl.includes("vids.google.com")
              ? "clean"
              : undefined,
    }
    setAccounts([...accounts, a])
    setAddAccountOpen(false)
    if (a.url && a.url.includes("flow.google")) {
      // Akun Flow baru mulai dari status pemanasan: otomasi mati
      // sampai user menandainya Ready di Google Flow Accounts.
      void invoke("set_account_warmup", { accountId: a.id, status: "new" }).catch(() => {})
    }
  }
  const updateProfileAvatar = (avatar: string) => {
    const next = { ...profile, avatar }
    setProfile(next)
    localStorage.setItem("akariumulti-profile", JSON.stringify(next))
  }
// ========================================================
  // 1. EFEK UNTUK MEMUAT AKUN (Diperkuat Anti-Error)
  // ========================================================
  useEffect(() => {
    if (!licensed || accountsLoaded) return
    void loadAccounts().then((saved) => {
      // Pastikan data yang masuk adalah Array (Daftar), bukan null
      if (saved && Array.isArray(saved)) {
        setAccounts(saved as Account[]);
      } else {
        setAccounts([]);
      }
    }).finally(() => setAccountsLoaded(true))
  }, [licensed, accountsLoaded])

  useEffect(() => {
    if (licensed && accountsLoaded) void saveAccounts(accounts)
  }, [accounts, licensed, accountsLoaded])

  // ========================================================
  // 2. EFEK UNTUK MEMUAT CUSTOM WEB (Diperkuat Anti-Error)
  // ========================================================
  useEffect(() => {
    if (!licensed || servicesLoaded) return
    void loadServices().then((saved) => {
      // Pastikan data yang masuk adalah Array (Daftar), bukan null
      if (saved && Array.isArray(saved)) {
        setCustomServices(saved);
      } else {
        setCustomServices([]);
      }
    }).finally(() => setServicesLoaded(true))
  }, [licensed, servicesLoaded])

  useEffect(() => {
    if (licensed && servicesLoaded) void saveServices(customServices)
  }, [customServices, licensed, servicesLoaded])
  useEffect(() => {
    const activeStillExists = active !== null && accounts.some((account) => account.id === active.id)
    if (view === "flow" && !activeStillExists) {
      setActive(null)
      setFullView(false)
      setNavigatorOpen(false)
      setView("accounts")
    } else if (view !== "flow" && (fullView || navigatorOpen)) {
      setFullView(false)
      setNavigatorOpen(false)
    }
  }, [active, accounts, view, fullView, navigatorOpen])
  // Buka akun dari jalur API/worker (POST /accounts/{id}/open atau job
  // yang berjalan) tiba sebagai event dari Rust: perlakukan sama
  // seperti klik manual — jadikan akun itu aktif di layar Flow, supaya
  // WebView tampil pada bounds layout (di bawah toolbar), bukan
  // bounds rumus yang melayang di atas layar lain.
  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    void listen<string>("akariu-open-account", (event) => {
      const account = accounts.find((a) => a.id === event.payload)
      if (account) {
        setActive(account)
        setView("flow")
      }
    })
      .then((fn) => {
        if (cancelled) fn()
        else unlisten = fn
      })
      .catch(() => {})
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [accounts])
  const favoriteCount = accounts.filter((a) => a.favorite).length
const visible = useMemo(() => {
    return accounts.filter((a) => {
      const matchesSearch = `${a.name} ${a.email}`.toLowerCase().includes(query.toLowerCase());
      if (!matchesSearch) return false;
      if (view === "favorites") return a.favorite;
      if (view === "flow-accounts") return !a.url || a.url.includes("flow.google");
      if (view === "claude-accounts") return a.url && a.url.includes("claude.ai");
      
      // Filter untuk Custom Web
      if (view.startsWith("custom-")) {
        const customId = view.replace("custom-", "");
        const targetService = customServices.find(s => s.id === customId);
        if (targetService) {
          return a.url === targetService.url;
        }
        return false;
      }
      
      return true;
    });
  }, [accounts, query, view, customServices]);
  const displayed = useMemo(() => {
    if (!dragPreviewIds || view !== "accounts") return visible
    const byId = new Map(accounts.map((account) => [account.id, account]))
    return dragPreviewIds.map((id) => byId.get(id)).filter(Boolean) as Account[]
  }, [accounts, dragPreviewIds, view, visible])
  const finishPointerDrag = (commit: boolean) => {
    const sourceId = dragSourceIdRef.current
    const targetId = dragTargetIdRef.current
    if (commit && sourceId && targetId && sourceId !== targetId) {
      setAccounts((current) => {
        const sourceIndex = current.findIndex((a) => a.id === sourceId)
        const targetIndex = current.findIndex((a) => a.id === targetId)
        if (sourceIndex < 0 || targetIndex < 0) return current
        const next = [...current]
        const [source] = next.splice(sourceIndex, 1)
        const insertionIndex = next.findIndex((a) => a.id === targetId)
        next.splice(insertionIndex + (dragInsertAfterRef.current ? 1 : 0), 0, source)
        return next.map((a, index) => ({ ...a, order: index }))
      })
    }
    if (dragSourceRef.current && dragPointerIdRef.current !== null) {
      try { dragSourceRef.current.releasePointerCapture(dragPointerIdRef.current) } catch { }
    }
    dragSourceRef.current = null
    dragPointerIdRef.current = null
    dragSourceIdRef.current = null
    dragTargetIdRef.current = null
    setDraggingId(null)
    setDragTargetId(null)
    setDragPreviewIds(null)
  }
  useEffect(() => {
    const accountAtPoint = (x: number, y: number) => {
      const candidates = Array.from(document.querySelectorAll<HTMLElement>("[data-account-id]"))
        .filter((element) => element.dataset.accountId !== dragSourceIdRef.current)
        .map((element) => ({ element, rect: element.getBoundingClientRect() }))
      const hit = candidates.find(({ rect }) =>
        x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
      )
      if (hit) return { id: hit.element.dataset.accountId || null, after: x > (hit.rect.left + hit.rect.right) / 2 }
      const nearest = candidates
        .map(({ element, rect }) => ({
          element,
          rect,
          distance: Math.hypot((rect.left + rect.right) / 2 - x, (rect.top + rect.bottom) / 2 - y),
        }))
        .sort((a, b) => a.distance - b.distance)[0]
      if (!nearest) return null
      return { id: nearest.element.dataset.accountId || null, after: x > (nearest.rect.left + nearest.rect.right) / 2 }
    }
    const onMove = (event: PointerEvent) => {
      if (dragPointerIdRef.current !== event.pointerId) return
      event.preventDefault()
      setDragPoint({ x: event.clientX, y: event.clientY })
      const hit = accountAtPoint(event.clientX, event.clientY)
      const targetId = hit?.id || null
      dragInsertAfterRef.current = hit?.after || false
      dragTargetIdRef.current = targetId
      setDragTargetId(targetId)
      if (targetId) setDragPreviewIds((current) => {
        const ids = current || accounts.map((a) => a.id)
        const from = ids.indexOf(dragSourceIdRef.current || "")
        const to = ids.indexOf(targetId)
        if (from < 0 || to < 0 || from === to) return ids
        const next = [...ids]
        const [moved] = next.splice(from, 1)
        const targetIndex = next.indexOf(targetId)
        next.splice(targetIndex + (dragInsertAfterRef.current ? 1 : 0), 0, moved)
        return next
      })
    }
    const onUp = (event: PointerEvent) => {
      if (dragPointerIdRef.current === event.pointerId) finishPointerDrag(true)
    }
    const onCancel = (event: PointerEvent) => {
      if (dragPointerIdRef.current === event.pointerId) finishPointerDrag(false)
    }
    window.addEventListener("pointermove", onMove, { passive: false })
    window.addEventListener("pointerup", onUp)
    window.addEventListener("pointercancel", onCancel)
    return () => {
      window.removeEventListener("pointermove", onMove)
      window.removeEventListener("pointerup", onUp)
      window.removeEventListener("pointercancel", onCancel)
    }
  }, [accounts])
  const beginPointerDrag = (id: string, event: React.PointerEvent<HTMLElement>) => {
    if (event.button !== 0 || view !== "accounts" || query.trim()) return
    if ((event.target as HTMLElement).closest("button, a, input, textarea, select")) return
    const rect = event.currentTarget.getBoundingClientRect()
    event.preventDefault()
    event.currentTarget.setPointerCapture(event.pointerId)
    dragSourceRef.current = event.currentTarget
    dragPointerIdRef.current = event.pointerId
    dragSourceIdRef.current = id
    dragTargetIdRef.current = null
    dragInsertAfterRef.current = false
    setDraggingId(id)
    setDragTargetId(null)
    setDragPreviewIds(accounts.map((a) => a.id))
    setDragOffset({ x: event.clientX - rect.left, y: event.clientY - rect.top })
    setDragPoint({ x: event.clientX, y: event.clientY })
  }
  const activateLicense = async () => {
    if (!key.trim()) { 
      setLicenseError("Masukkan kunci lisensi terlebih dahulu"); 
      return; 
    }
    
    setLicenseChecking(true); 
    setLicenseError("");
    
    try {
      // Ini akan memanggil Rust yang sekarang terhubung ke Keygen
      const activated = await invoke<LicenseState>("activate_license", { licenseKey: key });
      
      setLicenseState(activated); 
      setLicensed(true);
      setKey(""); // Bersihkan input
      
      const w = getCurrentWindow();
      await invoke("expand_main_window"); 
      await w.show(); 
      await w.setFocus(); 
    } catch (error) { 
      // Akan menampilkan alasan DARI SERVER (misal: "Lisensi kedaluwarsa" dll)
      setLicenseError(typeof error === "string" ? error : "Gagal terhubung ke Server");
    } finally { 
      setLicenseChecking(false); 
    }
  }
  const openLicensePurchase = (url?: string) =>
    invoke("open_external_url", { url: url || LICENSE_PURCHASE_URL })
// Paksa pindah ke halaman License jika belum ada lisensi (kecuali sedang buka Info)
  useEffect(() => {
    if (!licenseChecking && !licensed && view !== "info" && view !== "license") {
      setView("license")
    }
  }, [licensed, licenseChecking, view])
  // WebView Flow hanya boleh tampil di layar Flow. Setiap kali user
  // pindah menu, sembunyikan WebView yang sedang tampil — termasuk
  // yang dibuka worker lewat API sesudah menjalankan job (tanpa ini,
  // WebView hasil job tetap melayang menutupi halaman lain dan tidak
  // bisa ditutup dari GUI karena tombol Kembali layar Flow tidak
  // terjangkau). close_google_flow tanpa argumen menyembunyikan
  // WebView aktif dan tidak berbuat apa-apa bila tidak ada.
  useEffect(() => {
    if (view !== "flow") {
      void invoke("close_google_flow").catch(() => {})
    }
  }, [view])
  if (view === "flow" && active)
    return (
      <div className={`app ${fullView ? "full" : ""}`}>
  {!fullView && <Sidebar view="flow" setView={setView} profile={profile} licenseState={licenseState} customServices={customServices} onAddService={() => setAddServiceOpen(true)} onDeleteService={deleteService} licensed={licensed} websiteUrl={appConfig.websiteUrl} />}
        <main className="content flow-content">
          <FlowShell
            account={active}
            accounts={accounts}
            fullView={fullView}
            navigatorOpen={navigatorOpen}
            onToggleFullView={() => {
              setNavigatorOpen(false)
              setFullView((current) => !current)
            }}
            onToggleNavigator={() => setNavigatorOpen((current) => !current)}
            onSelectAccount={(account) => {
              setNavigatorOpen(false)
              if (account.id !== active.id) setActive(account)
            }}
            onBack={() => {
              void invoke("close_google_flow")
              setFullView(false)
              setNavigatorOpen(false)
              setView("accounts")
            }}
          />
        </main>
      </div>
    )
  return (
    <div className="app">
      <Sidebar view={view} setView={setView} profile={profile} licenseState={licenseState} customServices={customServices} onAddService={() => setAddServiceOpen(true)} onDeleteService={deleteService} licensed={licensed} websiteUrl={appConfig.websiteUrl} />
      <main className="content">
        <header>
          <div>
            <div className="eyebrow">
              AKARIUMULTI /{" "}
              {view === "settings"
                ? "SETTINGS"
                : view === "favorites"
                ? "FAVORITES"
                : view === "automation"
                ? "OTOMASI AI"
                : view.toUpperCase()}
            </div>
            <h1>
              {view === "settings" ? "Settings"
                : view === "favorites" ? "Favorite Accounts"
                : view === "license" ? "License"
                : view === "updates" ? "Updates"
                : view === "info" ? "How to Use AkariuMulti"
                : view === "flow-accounts" ? "Google Flow Accounts"
                : view === "claude-accounts" ? "Claude Accounts"
                : view === "automation" ? "Otomasi AI"
                : view === "guide" ? "Panduan Otomasi AI"
                : "All Accounts"}
            </h1>
            <p>
              {view === "settings"
                ? "Keep AkariuMulti personal, private, and ready to use."
                : view === "favorites"
                ? "Your favorite Google Flow accounts in one place."
                : view === "license"
                ? "Choose the AkariuMulti license that fits your needs."
                : view === "updates"
                ? "Keep AkariuMulti up to date with the latest version."
                : view === "info"
                ? "A quick guide to managing your Google Flow accounts."
                : view === "automation"
                ? "Koneksi API, folder hasil, default job, dan tempo aman untuk asisten AI Anda."
                : "Manage your Google Flow accounts in one place."}
            </p>
            {view === "accounts" && (
              <div className="account-count">
                {accounts.length}{" "}
                {accounts.length === 1 ? "Account" : "Accounts"}
              </div>
            )}
            {view === "favorites" && (
              <div className="account-count">{favoriteCount} Favorites</div>
            )}
          </div>
          {view === "accounts" && (
            <div className="header-actions">
              <div className="search">
                ⌕
                <input
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder="Search accounts..."
                />
              </div>
              <button className="primary" onClick={handleAddAccount}>
                ＋ Add Account
              </button>
            </div>
          )}
        </header>
        {view === "settings" ? (
          <Settings profile={profile} onAvatarChange={updateProfileAvatar} />
        ) : view === "automation" ? (
          automationUnlocked ? <AutomationPage /> : <AutomationLocked onBuy={() => setView("license")} />
        ) : view === "guide" ? (
          automationUnlocked ? <GuidePage /> : <AutomationLocked onBuy={() => setView("license")} />
        ) : view === "license" ? (
          <LicensePage 
            licenseState={licenseState} 
            onBuy={(url) => openLicensePurchase(url)} 
            licensed={licensed}
            licenseKey={key}
            setLicenseKey={setKey}
            onActivate={activateLicense}
            licenseChecking={licenseChecking}
            licenseError={licenseError}
            plans={appConfig.plans}
          />
        ) : view === "updates" ? (
          <UpdatesPage />
        ) : view === "info" ? (
          <InfoPage />
        ) : (
          <>
            {view === "flow-accounts" && (
              <div className="warmup-guide">
                <b>Warm up new accounts first</b>
                <p>
                  Brand-new Google accounts that jump straight into automation can be flagged
                  for “unusual activity”. Keep new accounts in warm-up: log in and browse Flow
                  by hand, make 1–2 manual generations over 1–2 days, then mark the account
                  Ready to unlock automation. The automation worker skips accounts that are
                  New, Warming up, in Cooldown, or Quarantined.
                </p>
              </div>
            )}
            <div className="grid">
              {displayed.map((a) => (
                <Card
                  key={a.id}
                  a={a}
                  customServices={customServices}
                  menuOpen={menu === a.id}
                  onMenu={() => setMenu(menu === a.id ? null : a.id)}
                  onOpen={() => {
                    setActive(a)
                    setView("flow")
                  }}
                  onFavorite={() => handleToggleFavorite(a)}
                  onDelete={() => handleDelete(a)}
                  onRename={() => handleRename(a)}
                  warmup={view === "flow-accounts" ? { status: warmupList.find((w) => w.account_id === a.id)?.status ?? "ready", quarantined: flowQuarantine.some((q) => q.account_id === a.id) } : null}
                  credit={view === "flow-accounts" ? flowCredits.find((c) => c.account_id === a.id) ?? null : null}
                  onWarmup={view === "flow-accounts" ? (status) => void handleWarmup(a.id, status) : undefined}
                  dragEnabled={view === "accounts" && !query.trim()}
                  isDragging={draggingId === a.id}
                  isDropTarget={dragTargetId === a.id}
                  onPointerDown={(event) => beginPointerDrag(a.id, event)}
                />
              ))}
              {view === "accounts" && (
                <AddAccountCard onAdd={handleAddAccount} />
              )}
            </div>
            {draggingId && <DragPreview account={accounts.find((a) => a.id === draggingId) || null} point={dragPoint} offset={dragOffset} />}
          </>
        )}
        {dialog && (
          <div className="overlay">
            <div className="dialog">
              <h2>Delete {dialog.name}?</h2>
              <p>
                This removes the account card from AkariuMulti. Your Google
                account is not affected.
              </p>
              <div className="dialog-actions">
                <button className="secondary" onClick={() => setDialog(null)}>
                  Cancel
                </button>
                <button
                  className="danger"
                  onClick={() => void confirmDelete()}
                >
                  Delete account
                </button>
              </div>
            </div>
          </div>
        )}
        {addAccountOpen && (
          <div className="overlay">
            <div className="dialog" role="dialog" aria-modal="true" aria-labelledby="add-account-title">
              <h2 id="add-account-title">Add Account</h2>
              <p>Enter a name for this account.</p>
              
              <input
                autoFocus
                value={newAccountName}
                onChange={(event) => {
                  setNewAccountName(event.target.value)
                  setAddAccountError("")
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") createAccount()
                }}
                placeholder="Enter account name"
                maxLength={80}
              />

              <select 
                value={newAccountUrl} 
                onChange={(e) => setNewAccountUrl(e.target.value)}
                style={{ width: "100%", height: "46px", marginTop: "10px", borderRadius: "10px", background: "var(--bg-panel)", color: "var(--text)", border: "1px solid var(--border)", padding: "0 14px" }}
              >
                <option value="https://flow.google">Google Flow</option>
                <option value="https://claude.ai">Claude</option>
                {/* Looping untuk Custom Services */}
                {customServices.map((service) => (
                  <option key={service.id} value={service.url}>{service.name}</option>
                ))}
              </select>

              <select
                value={newAccountEngine}
                onChange={(e) => setNewAccountEngine(e.target.value)}
                style={{ width: "100%", height: "46px", marginTop: "10px", borderRadius: "10px", background: "var(--bg-panel)", color: "var(--text)", border: "1px solid var(--border)", padding: "0 14px" }}
              >
                <option value="auto">Display engine: Automatic</option>
                <option value="clean">Display engine: Clean WebView2</option>
                <option value="tauri">Display engine: Standard WebView</option>
              </select>

              {newAccountEngine === "clean" && (
                <p className="dialog-note">
                  The clean WebView2 engine loads Google Docs-family sites
                  (Vids, Docs, Slides) and any site the standard WebView
                  cannot load.
                </p>
              )}

              {newAccountUrl.includes("flow.google") && (
                <p className="dialog-note">
                  New Google Flow accounts start in Warm-up: automation stays off for this
                  account until you mark it Ready in Google Flow Accounts. Warm it up first
                  with a few manual generations over 1–2 days.
                </p>
              )}

              {addAccountError && <p className="dialog-error">{addAccountError}</p>}
              
              <div className="dialog-actions">
                <button className="secondary" onClick={() => setAddAccountOpen(false)}>
                  Cancel
                </button>
                <button className="primary" onClick={createAccount}>
                  Add Account
                </button>
              </div>
            </div>
          </div>
        )}
      {/* BAGIAN PERBAIKAN 2: Penutup Main dan Div yang hilang */}
        {addServiceOpen && (
          <div className="overlay">
            <div className="dialog" role="dialog" aria-modal="true">
              <h2>Add Custom Web</h2>
              <p>Masukkan nama dan URL website baru.</p>
              
              <input
                autoFocus
                value={newServiceName}
                onChange={(event) => {
                  setNewServiceName(event.target.value)
                  setAddServiceError("")
                }}
                placeholder="Nama Web (misal: ChatGPT)"
                maxLength={40}
              />

              <input
                value={newServiceUrl}
                onChange={(event) => {
                  setNewServiceUrl(event.target.value)
                  setAddServiceError("")
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") createService()
                }}
                placeholder="URL (misal: chatgpt.com)"
                style={{ marginTop: "10px", width: "100%", height: "46px", borderRadius: "10px", background: "var(--bg-panel)", color: "var(--text)", border: "1px solid var(--border)", padding: "0 14px" }}
              />

              {addServiceError && <p className="dialog-error">{addServiceError}</p>}
              
              <div className="dialog-actions">
                <button className="secondary" onClick={() => setAddServiceOpen(false)}>
                  Cancel
                </button>
                <button className="primary" onClick={createService}>
                  Add Web
                </button>
              </div>
            </div>
          </div>
        )}
      </main>
    </div>
  )
}
// ========================================================

function Brand() {
  return (
    <div className="brand">
      <img className="brand-image" src="/foursquare.png" alt="AkariuMulti logo" />
      <span>AKARIUMULTI</span>
    </div>
  )
}
function ThemeToggle() {
  const [theme, setTheme] = useState<string>(() => {
    try { return localStorage.getItem("akariumulti-theme") || "dark" } catch { return "dark" }
  })
  useEffect(() => {
    document.documentElement.dataset.theme = theme
    try { localStorage.setItem("akariumulti-theme", theme) } catch { /* abaikan */ }
  }, [theme])
  const light = theme === "light"
  return (
    <button onClick={() => setTheme(light ? "dark" : "light")}>
      <span>{light ? "Tema Gelap" : "Tema Terang"}</span>
    </button>
  )
}

function Sidebar({
  view,
  setView,
  profile,
  licenseState,
  customServices,
  onAddService,
  onDeleteService,
  licensed, // <--- TAMBAHKAN INI
  websiteUrl, 
}: {
  licensed: boolean
  websiteUrl: string 
  view: string
  setView: (v: any) => void
  profile: { name: string; avatar: string | null }
  licenseState: LicenseState | null
  customServices: import("./services/service-store").CustomService[]
  onAddService: () => void
  onDeleteService: (id: string, name: string) => void
}) {
  return (
    <aside>
      <Brand />
      <div className="side-label">WORKSPACE</div>
      
      <button disabled={!licensed} className={view === "accounts" ? "active" : ""} onClick={() => setView("accounts")}>
        <SidebarIcon name="accounts" /> <span>All Accounts</span>
      </button>
      
      <button disabled={!licensed} className={view === "flow-accounts" ? "active" : ""} onClick={() => setView("flow-accounts")}>
        <SidebarIcon name="accounts" /> <span>Flow</span>
      </button>

      <button disabled={!licensed} className={view === "claude-accounts" ? "active" : ""} onClick={() => setView("claude-accounts")}>
        <SidebarIcon name="accounts" /> <span>Claude</span>
      </button>

      <button disabled={!licensed} className={view === "favorites" ? "active" : ""} onClick={() => setView("favorites")}>
        <SidebarIcon name="favorites" /> <span>Favorites</span>
      </button>
      {/* CUSTOM SERVICES SECTION */}
      {customServices.length > 0 && <div className="side-label">CUSTOM WEB</div>}
      
      {customServices.map((service) => (
        <div key={service.id} style={{ display: "flex", width: "100%", alignItems: "center" }}>
          <button
            disabled={!licensed}
            className={view === `custom-${service.id}` ? "active" : ""}
            onClick={() => setView(`custom-${service.id}`)}
            style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}
          >
            <SidebarIcon name="accounts" /> <span>{service.name}</span>
          </button>
          <button 
            onClick={() => onDeleteService(service.id, service.name)}
            style={{ background: "transparent", border: "none", color: "var(--text-faint)", width: "30px", padding: 0, cursor: "pointer", fontSize: "12px" }}
            title="Hapus web ini"
          >
            ✕
          </button>
        </div>
      ))}

      <button disabled={!licensed} onClick={onAddService} style={{ color: "var(--text-faint)", marginTop: "4px" }}>
        <span>＋ Add Custom Web</span>
      </button>
      <div className="rule" />
<div className="side-label">GENERAL</div>
      <button
        className={view === "license" ? "active" : ""}
        onClick={() => setView("license")}
      >
        <SidebarIcon name="license" /> <span>License</span>
      </button>

      {/* Menu Updates dihapus */}

      <button
        className={view === "info" ? "active" : ""}
        onClick={() => setView("info")}
      >
        <SidebarIcon name="info" /> <span>Info</span>
      </button>

      <button disabled={!licensed} className={view === "automation" ? "active" : ""} onClick={() => setView("automation")}>
        <SidebarIcon name="automation" /> <span>Otomasi AI</span>
      </button>
      <button disabled={!licensed} className={view === "guide" ? "active" : ""} onClick={() => setView("guide")}>
        <SidebarIcon name="guide" /> <span>Panduan</span>
      </button>
{/* --- TAMBAHKAN TOMBOL WEBSITE & KOMUNITAS DI SINI --- */}
      <button
        onClick={() => invoke("open_external_url", { url: websiteUrl })}
      >
        <SidebarIcon name="website" /> <span>Website & Support</span>
      </button>
      {/* Menu Settings dihapus */}
      <ThemeToggle />
      <div className="side-bottom">
        <div 
          className="avatar" 
          style={{ 
            // Jika licensed aktif, pakai gradasi menyala. Jika tidak, pakai warna abu-abu gelap
            background: licensed 
              ? "linear-gradient(135deg, #6366f1 0%, #a855f7 100%)" 
              : "var(--border-faint)", 
            
            // Jika licensed aktif, teks putih. Jika tidak, teks abu-abu redup
            color: licensed ? "white" : "var(--text-faint)", 
            
            border: "none",
            
            // Jika licensed aktif, berikan efek cahaya (glow). Jika tidak, hilangkan cahayanya
            boxShadow: licensed 
              ? "0 4px 12px rgba(168, 85, 247, 0.4)" 
              : "none",
              
            transition: "all 0.5s ease" // Efek transisi halus saat berubah warna
          }}
        >
          {profile.avatar ? (
            <img src={profile.avatar} alt="AkariuMulti profile" />
          ) : (
            "AM" 
          )}
        </div>
        <div>
          <div className="side-license-info">
            <small>
              <span>License {licenseState ? licenseStatusLabel(licenseState.status) : "Unavailable"}: <b>{licenseState ? licensePlanLabel(licenseState.plan) : "—"}</b></span>
              <span>Expired: <b>{licenseExpiryLabel(licenseState)}</b></span>
            </small>
          </div>
        </div>
      </div>
    </aside>
  )
}
function SidebarIcon({ name }: { name: "accounts" | "favorites" | "license" | "updates" | "info" | "settings" | "website" | "automation" | "guide" }) {
  const common = { width: 16, height: 16, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", strokeWidth: 1.8, strokeLinecap: "round" as const, strokeLinejoin: "round" as const, "aria-hidden": true }
  const paths = {
    accounts: <><rect x="4" y="4" width="6" height="6" rx="1" /><rect x="14" y="4" width="6" height="6" rx="1" /><rect x="4" y="14" width="6" height="6" rx="1" /><rect x="14" y="14" width="6" height="6" rx="1" /></>,
    favorites: <path d="m12 4 2.5 5.1 5.6.8-4 4 1 5.6-5.1-2.7-5.1 2.7 1-5.6-4-4 5.6-.8L12 4Z" />,
    license: <><path d="M7 4h10l2 3v11a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V7l2-3Z" /><path d="M9 4v4h6V4M9 13h6M9 17h4" /></>,
    updates: <><path d="M20 11a8 8 0 0 0-14.7-4L4 9" /><path d="M4 4v5h5M4 13a8 8 0 0 0 14.7 4L20 15" /><path d="M20 20v-5h-5" /></>,
    info: <><circle cx="12" cy="12" r="8.5" /><path d="M12 11v5M12 8h.01" /></>,
    settings: <><path d="M4 6h16M4 12h16M4 18h16" /><circle cx="9" cy="6" r="1.8" fill="currentColor" stroke="none" /><circle cx="15" cy="12" r="1.8" fill="currentColor" stroke="none" /><circle cx="10" cy="18" r="1.8" fill="currentColor" stroke="none" /></>,
// --- TAMBAHKAN BARIS INI UNTUK IKON WEBSITE ---
    website: <><circle cx="12" cy="12" r="10" /><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z" /><path d="M2 12h20" /></>,
    automation: <path d="M13 2 4.5 13.5H11L9.8 22l8.7-11.5H12L13 2Z" />,
    guide: <><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2Z" /><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" /></>,
  }
  return <svg className="sidebar-icon" {...common}>{paths[name]}</svg>
}
function LicensePage({ 
  licenseState, 
  onBuy,
  licensed,
  licenseKey,
  setLicenseKey,
  onActivate,
  licenseChecking,
  plans, 
  licenseError
}: { 
  licenseState: LicenseState | null; 
  onBuy: (url?: string) => void;
  licensed: boolean;
  licenseKey: string;
  setLicenseKey: (k: string) => void;
  onActivate: () => void;
  licenseChecking: boolean;
  licenseError: string;
  plans: any[]; 
}) {
  return (
    <div className="feature-page">
      {!licensed && (
        <section className="info-card" style={{ marginBottom: "20px" }}>
          <div className="eyebrow">ACTIVATION</div>
          <h2>Enter your license</h2>
          <p>Activate AkariuMulti to unlock all workspaces and features.</p>
          <input
            autoFocus
            value={licenseKey}
            onChange={(e) => setLicenseKey(e.target.value)}
            placeholder="Enter your license key"
            onKeyDown={(e) => e.key === "Enter" && onActivate()}
            disabled={licenseChecking}
            style={{ width: "100%", height: "46px", borderRadius: "10px", background: "var(--bg-panel)", color: "var(--text)", border: "1px solid var(--border)", padding: "0 14px", marginTop: "10px", marginBottom: "10px" }}
          />
          <button className="primary wide" onClick={onActivate} disabled={licenseChecking}>
            {licenseChecking ? "Activating…" : "Activate AkariuMulti →"}
          </button>
          {licenseError && <p className="dialog-error" style={{marginTop: "10px"}}>{licenseError}</p>}
        </section>
      )}

      {licensed && (
        <section className="license-info">
          <div className="eyebrow">CURRENT LICENSE</div>
          <h2>Current License</h2>
          <div className="license-stats">
            <span>
              <b>Plan</b>
              {licenseState ? licensePlanLabel(licenseState.plan) : "—"}
            </span>
            <span>
              <b>Status</b>
              {licenseState ? licenseStatusLabel(licenseState.status) : "Unavailable"}
            </span>
            <span>
              <b>Expires</b>
              {licenseExpiryLabel(licenseState)}
            </span>
          </div>
        </section>
      )}

      <div className="plan-grid">
        {plans.map((plan) => (
          <section className="plan-card" key={plan.name}>
            <div className="eyebrow">{plan.name.toUpperCase()}</div>
            <s>{plan.originalPrice}</s>
            <strong>{plan.price}</strong>
            <p>{plan.description}.</p>
            <button className="primary" onClick={() => onBuy(plan.url)}>
              {plan.buttonText}
            </button>
          </section>
        ))}
      </div>
    </div>
  )
}
function UpdatesPage() {
  type UpdatePhase = "checking" | "upToDate" | "available" | "downloading" | "installing" | "relaunching" | "error"
  const [phase, setPhase] = useState<UpdatePhase>("checking")
  const [currentVersion, setCurrentVersion] = useState("—")
  const [latestVersion, setLatestVersion] = useState("—")
  const [releaseNotes, setReleaseNotes] = useState<string[]>([])
  const [availableUpdate, setAvailableUpdate] = useState<Update | null>(null)
  const [downloaded, setDownloaded] = useState(0)
  const [contentLength, setContentLength] = useState<number | null>(null)
  const checking = useRef(false)

  const checkForUpdates = async () => {
    if (checking.current) return
    checking.current = true
    setPhase("checking")
    try {
      const installedVersion = await getVersion()
      setCurrentVersion(installedVersion)
      const update = await check()
      setAvailableUpdate(update)
      if (!update) {
        setLatestVersion(installedVersion)
        setReleaseNotes([])
        setPhase("upToDate")
        return
      }
      setLatestVersion(update.version)
      setReleaseNotes(update.body ? update.body.split(/\r?\n/).filter(Boolean) : [])
      setPhase("available")
    } catch {
      setAvailableUpdate(null)
      setPhase("error")
    } finally {
      checking.current = false
    }
  }

  useEffect(() => {
    void checkForUpdates()
  }, [])

  const installUpdate = async () => {
    if (!availableUpdate) return
    setDownloaded(0)
    setContentLength(null)
    setPhase("downloading")
    try {
      await availableUpdate.downloadAndInstall((event) => {
        if (event.event === "Started") {
          setContentLength(event.data.contentLength ?? null)
          setDownloaded(0)
        } else if (event.event === "Progress") {
          setDownloaded((value) => value + event.data.chunkLength)
        } else if (event.event === "Finished") {
          setPhase("installing")
        }
      })
      setPhase("relaunching")
      await relaunch()
    } catch {
      setPhase("error")
    }
  }

  const status: Record<UpdatePhase, string> = {
    checking: "Checking for updates",
    upToDate: "Up to date",
    available: "Update available",
    downloading: "Downloading",
    installing: "Installing",
    relaunching: "Relaunching",
    error: "Update unavailable",
  }
  const progress = contentLength ? Math.min(100, Math.round((downloaded / contentLength) * 100)) : null
  const busy = phase === "checking" || phase === "downloading" || phase === "installing" || phase === "relaunching"

  return (
    <div className="feature-page">
      <section className="info-card">
        <div>
          <div className="eyebrow">CURRENT VERSION</div>
          <h2>{currentVersion}</h2>
        </div>
        <div>
          <div className="eyebrow">LATEST VERSION</div>
          <h2>{latestVersion}</h2>
        </div>
        <span className="badge">{status[phase]}</span>
        <button className="primary" disabled={busy || phase === "upToDate" || !availableUpdate} onClick={() => void installUpdate()}>
          {phase === "downloading" ? "Downloading…" : phase === "installing" ? "Installing…" : phase === "relaunching" ? "Relaunching…" : "Update Now"}
        </button>
        {phase === "error" && <button className="secondary" onClick={() => void checkForUpdates()}>Retry</button>}
        {phase === "downloading" && <div className="update-progress" role="status">{progress === null ? `${Math.round(downloaded / 1024)} KB downloaded` : `${progress}% downloaded`}</div>}
      </section>
      <section className="info-card release-notes">
        <div className="eyebrow">WHAT'S NEW</div>
        {releaseNotes.length === 0 && <p>{phase === "upToDate" ? "You are using the latest version." : "Release notes are not available."}</p>}
        {releaseNotes.map((note) => (
          <p key={note}>• {note}</p>
        ))}
      </section>
    </div>
  )
}
function InfoPage() {
  // 1. Ubah default dari "en" menjadi "id"
  const [lang, setLang] = useState<"en" | "id">("id")

  // 2. Tambahkan info tentang Custom Web di konten teksnya
  const content = {
    en: {
      steps: [
        ["The Ultimate Account Pool", "Keep all your Google Flow, Claude, and ANY custom AI websites in one single workspace."],
        ["Add Custom Websites", "Not limited to default websites. You can add your own favorite AI tools or web apps by clicking '+ Add Custom Web'."],
        ["One-Click Switching", "Jump from one account to another instantly without the tedious process of logging in and out."],
        ["Beat Generation Limits", "Hit your daily usage limit on one account? Just click on your backup account and continue your work."]
      ],
      whyTitle: "Why choose AkariuMulti over a browser?",
      whySubtitle: "Maximize your productivity and efficiency.",
      whyBadge: "WORK SMART",
      reasons: [
        ["🚫 Zero Tab Clutter", "Stop getting lost in dozens of open tabs. AkariuMulti keeps your workspace clean in one dedicated app."],
        ["⚡ Instant Transitions", "Time is money. Switching between accounts takes literally one click, saving you time."],
        ["🤖 All-in-One Hub", "Run Flow, Claude, or ANY custom web apps side-by-side smoothly in a single interface."],
        ["🛡️ Focused Resource", "Designed specifically to handle multiple AI accounts efficiently without eating up your RAM."]
      ]
    },
    id: {
      steps: [
        ["Pusat Akun Terpadu", "Kumpulkan semua akun Google Flow, Claude, dan website AI CUSTOM apa pun yang anda punya untuk banyak akun (Penyedia kredit Harian) di satu tempat."],
        ["Bebas Tambah Website", "Tidak terbatas pada web bawaan. Anda bisa menambahkan web AI favorit Anda sendiri melalui menu '+ Add Custom Web' di Sidebar."],
        ["Pindah Akun 1 Klik", "Pindah antar akun secara instan. Bekerja lebih efisien tanpa repot login dan logout berulang kali."],
        ["Atasi Limit Harian", "Limit harian di satu akun habis? Cukup ganti ke akun cadanganmu dan lanjutkan pekerjaan tanpa hambatan."]
      ],
      whyTitle: "Mengapa memilih AkariuMulti dibanding browser?",
      whySubtitle: "Maksimalkan produktivitas dan efisiensi Anda.",
      whyBadge: "KERJA CERDAS",
      reasons: [
        ["🚫 Bebas Tab Menumpuk", "Berhenti pusing dengan puluhan tab. AkariuMulti menjaga ruang kerjamu tetap bersih di satu aplikasi khusus."],
        ["⚡ Transisi Instan", "Waktu adalah uang. Pindah antar akun hanya butuh satu klik, jauh lebih cepat daripada browser biasa."],
        ["🤖 Hub AI All-in-One", "Buka Flow, Claude, atau Web Custom Anda sendiri secara beriringan dengan lancar di satu antarmuka."],
        ["🛡️ Hemat Resource RAM", "Dirancang khusus untuk mengelola banyak akun AI secara efisien tanpa membuat komputer lemot."]
      ]
    }
  }

  const current = content[lang]

  return (
    <div className="feature-page info-page">
      {/* Tombol Pemilih Bahasa */}
      <div style={{ display: "flex", gap: "12px", marginBottom: "30px", justifyContent: "center" }}>
        <button 
          className={lang === "en" ? "primary" : "secondary"} 
          onClick={() => setLang("en")}
          style={{ width: "150px" }}
        >
          English
        </button>
        <button 
          className={lang === "id" ? "primary" : "secondary"} 
          onClick={() => setLang("id")}
          style={{ width: "150px" }}
        >
          Bahasa Indonesia
        </button>
      </div>

      <div className="info-steps">
        {current.steps.map((step, i) => (
          <section className="info-step" key={step[0]}>
            <div className="step-number">{String(i + 1).padStart(2, "0")}</div>
            <div>
              <h2>{step[0]}</h2>
              <p>{step[1]}</p>
            </div>
          </section>
        ))}
      </div>

      <section className="privacy-info info-card">
        <div className="privacy-heading">
          <div className="eyebrow">{current.whySubtitle.toUpperCase()}</div>
          <h2>{current.whyTitle}</h2>
          <span className="badge">{current.whyBadge}</span>
        </div>
        
        {current.reasons.map((reason) => (
          <div className="privacy-row" key={reason[0]}>
            <span>{reason[0].split(" ")[0]}</span>
            <div>
              <h3>{reason[0].substring(reason[0].indexOf(" ") + 1)}</h3>
              <p>{reason[1]}</p>
            </div>
          </div>
        ))}
      </section>
    </div>
  )
}
// ========================================================

function AddAccountCard({ onAdd }: { onAdd: () => void }) {
  return (
    <button className="add-card" onClick={onAdd}>
      <span>＋</span>
      <b>Add Account</b>
      <small>Add another Google Flow account</small>
    </button>
  )
}

function Card({
  a,
  customServices, // <--- TAMBAH INI
  menuOpen,
  onMenu,
  onOpen,
  onFavorite,
  onDelete,
  onRename,
  warmup,
  credit,
  onWarmup,
  dragEnabled,
  isDragging,
  isDropTarget,
  onPointerDown,
}: {
  a: Account
  customServices: import("./services/service-store").CustomService[] // <--- TAMBAH INI JUGA
  menuOpen: boolean
  onMenu: () => void
  onOpen: () => void
  onFavorite: () => void
  onDelete: () => void
  onRename: () => void
  warmup: { status: string; quarantined: boolean } | null
  credit: CreditEntry | null
  onWarmup?: (status: string) => void
  dragEnabled: boolean
  isDragging: boolean
  isDropTarget: boolean
  onPointerDown: (event: ReactPointerEvent<HTMLElement>) => void
}) {
  return (
    <article data-account-id={a.id} onPointerDown={onPointerDown} className={`card ${dragEnabled ? "is-draggable" : ""} ${isDragging ? "is-dragging" : ""} ${isDropTarget ? "is-drop-target" : ""}`}>
      <div className="card-top">
        <button
          className={`star ${a.favorite ? "fav" : ""}`}
          onClick={onFavorite}
        >
          {a.favorite ? "★" : "☆"}
        </button>
        <div className="menu-wrap">
          <button className="more" onClick={onMenu}>
            •••
          </button>
          {menuOpen && (
            <div className="account-menu">
              <button onClick={onRename}>Rename</button>
              <button onClick={onFavorite}>
                {a.favorite ? "Remove from Favorites" : "Add to Favorites"}
              </button>
              <div className="menu-rule" />
              <button className="menu-danger" onClick={onDelete}>
                Delete Account
              </button>
            </div>
          )}
        </div>
      </div>
      <div className="avatar large">
        <img
          src={a.avatarUrl || "/google-flow.png"}
          alt="Google Flow account"
          draggable={false}
        />
      </div>
<h2>{a.name}</h2>
      {(a.engine === "clean" ||
        (a.engine !== "tauri" &&
          ((a.url ?? "").includes("docs.google.com") ||
            (a.url ?? "").includes("vids.google.com")))) && (
        <div className="warmup-box">
          <span className="warmup-chip ready">WebView2 bersih</span>
        </div>
      )}
      {warmup && (
        <div className="warmup-box">
          <span className={`warmup-chip ${warmup.quarantined ? "quarantined" : warmup.status}`}>
            {warmup.quarantined ? "Quarantined" : warmup.status === "new" ? "New" : warmup.status === "warming" ? "Warming up" : warmup.status === "cooldown" ? "Cooldown" : "Ready"}
          </span>
          <p className="credit-line">
            {credit && credit.remaining !== null && credit.remaining !== undefined
              ? `Credits: ${credit.remaining}${credit.refresh ? ` · refresh ${credit.refresh}` : ""}`
              : "Credits not read yet"}
          </p>
          {warmup.quarantined ? (
            <p className="warmup-note">Release it from the Otomasi AI panel after a successful manual generation.</p>
          ) : (
            <div className="warmup-actions">
              {warmup.status === "new" && <button onClick={() => onWarmup?.("warming")}>Start Warm-up</button>}
              {(warmup.status === "new" || warmup.status === "warming") && <button onClick={() => onWarmup?.("ready")}>Mark as Ready</button>}
              {warmup.status === "ready" && <button onClick={() => onWarmup?.("cooldown")}>Start Cooldown</button>}
              {warmup.status === "cooldown" && <button onClick={() => onWarmup?.("ready")}>Release</button>}
            </div>
          )}
        </div>
      )}
      <button className="primary wide" onClick={onOpen}>
        {(() => {
          if (a.url?.includes("claude")) return "Open Claude"
          
          // Cek apakah URL akun sama dengan URL web custom
          const custom = customServices.find(s => s.url === a.url)
          if (custom) return `Open ${custom.name}`
          
          return "Open Google Flow"
        })()} <span>→</span>
      </button>
      <div className="card-links">
        <button onClick={onRename}>✎ Rename</button>
        <button onClick={onDelete}>⌫ Remove</button>
      </div>
    </article>
  )
}
function DragPreview({ account, point, offset }: { account: Account | null; point: { x: number; y: number }; offset: { x: number; y: number } }) {
  if (!account) return null
  return (
    <div className="custom-drag-layer" aria-hidden="true">
      <article className="drag-preview-card" style={{ transform: `translate3d(${point.x - offset.x}px, ${point.y - offset.y}px, 0) scale(1.04) rotate(2deg)` }}>
        <div className="card-top"><span className={`star ${account.favorite ? "fav" : ""}`}>{account.favorite ? "★" : "☆"}</span><span className="more">•••</span></div>
        <div className="avatar large"><img src={account.avatarUrl || "/google-flow.png"} alt="" /></div>
        <h2>{account.name}</h2>
        <div className="primary wide">
          {account.url?.includes("claude") ? "Open Claude" : "Open Google Flow"} <span>→</span>
        </div>
      </article>
    </div>
  )
}
function Settings({
  profile,
  onAvatarChange,
}: {
  profile: { name: string; avatar: string | null }
  onAvatarChange: (avatar: string) => void
}) {
  return (
    <div className="settings">
      <section>
        <label className="setting-icon profile-avatar-input">
          {profile.avatar ? (
            <img src={profile.avatar} alt="AkariuMulti profile" />
          ) : (
            "YK"
          )}
          <input
            id="profile-avatar-input"
            type="file"
            accept="image/*"
            onChange={(e) => {
              const file = e.target.files?.[0]
              if (!file) return
              const reader = new FileReader()
              reader.onload = () =>
                typeof reader.result === "string" &&
                onAvatarChange(reader.result)
              reader.readAsDataURL(file)
            }}
          />
          <button
            type="button"
            className="profile-avatar-edit"
            aria-label="Change profile photo"
            title="Change profile photo"
            onClick={(e) => {
              e.preventDefault()
              document.getElementById("profile-avatar-input")?.click()
            }}
          >
            ✎
          </button>
        </label>
        <div>
          <div className="eyebrow">PROFILE</div>
          <h2>Your AkariuMulti profile</h2>
          <p>Local desktop profile used for your account manager.</p>
        </div>
      </section>
      <section>
        <div>
          <div className="eyebrow">PRIVACY & SECURITY</div>
          <h2>Your data stays local</h2>
          <p>
            AkariuMulti stores account metadata on this device. Google passwords
            and credentials are never captured.
          </p>
        </div>
        <span className="badge">LOCAL ONLY</span>
      </section>
      <section>
        <div>
          <div className="eyebrow">ABOUT</div>
          <h2>
            AkariuMulti <span className="muted">{APP_VERSION}</span>
          </h2>
          <p>Google Flow desktop workspace and multi-account manager.</p>
        </div>
      </section>
    </div>
  )
}
interface QuarantineEntry {
  account_id: string
  reason: string
  detail: string
  at: number
}
interface JobSummary {
  id: string
  account_id: string
  mode: string
  status: string
  stage: string
  created_at: number
}
interface CreditEntry {
  account_id: string
  remaining: number | null
  last_cost: number | null
  refresh: string
  at: number
}
interface AutomationSettings {
  downloads_dir: string
  tailscale_enabled: boolean
  img_model: string
  img_ratio: string
  img_count: number
  img_download_resolution: string
  vid_model: string
  vid_ratio: string
  vid_resolution: string
  vid_duration: number
  vid_count: number
  vid_download_resolution: string
  vids_duration: number
  vids_ratio: string
  vids_resolution: string
  gap_min_secs: number
  gap_max_secs: number
  daily_cap: number
  page_zoom: number
  flow_engine: string
  wait_for_completion: boolean
  auto_download: boolean
  save_job_log: boolean
}

const AUTO_INPUT_STYLE = {
  width: "100%",
  height: "46px",
  borderRadius: "10px",
  background: "var(--bg-panel)",
  color: "var(--text)",
  border: "1px solid var(--border)",
  padding: "0 14px",
}
const AUTO_LABEL_STYLE = {
  display: "block",
  fontSize: "12px",
  color: "var(--text-faint)",
  marginBottom: "6px",
  marginTop: "12px",
}

function GuideBodyId({ copied, onCopy, scriptSaved, onDownloadScript, vidsScriptSaved, onDownloadVidsScript, pyScriptSaved, onDownloadPyScript, batSaved, onDownloadBat }: { copied: boolean; onCopy: () => void; scriptSaved: boolean; onDownloadScript: () => void; vidsScriptSaved: boolean; onDownloadVidsScript: () => void; pyScriptSaved: boolean; onDownloadPyScript: () => void; batSaved: boolean; onDownloadBat: () => void }) {
  return (
    <>
      <section>
        <div className="eyebrow panel-title">MULAI DI SINI</div>
        <p>
          AkariuMulti adalah pengelola banyak akun untuk web apa saja: setiap
          akun adalah profil terpisah dengan alamat web (custom web) dan sesi
          loginnya sendiri. <b>Otomasi AI</b> adalah kemampuan tambahannya
          untuk <b>Google Flow</b> — menjalankan job gambar/video lewat API,
          dapat dikendalikan asisten AI Anda sendiri atau skrip batch, dengan
          tempo aman dan penjagaan akun. Halaman ini hanya terbuka untuk
          lisensi berbayar (1 Bulan, 1 Tahun, Lifetime).
        </p>
      </section>

      <section>
        <div className="eyebrow panel-title">AKUN &amp; LOGIN</div>
        <ul>
          <li>Tambahkan akun lewat <b>Add Account</b>: beri nama, lalu tentukan alamat webnya — pilihan yang tersedia atau custom web apa saja. Untuk Otomasi AI, buat akun dengan web <b>Google Flow</b>.</li>
          <li>Login selalu dilakukan <b>manual oleh Anda</b> di dalam akun itu (kata sandi, OTP, captcha tidak pernah diotomatiskan). Login tersimpan per profil.</li>
          <li>Akun Flow dikenali dari alamat webnya (labs.google/fx/tools/flow atau flow.google.com) — agen AI Anda memakai alamat itu untuk membedakan akun Flow dari akun lain, bukan dari namanya.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">WAJIB: PEMANASAN AKUN FLOW BARU</div>
        <p>
          Akun Google baru yang langsung dipakai otomasi hampir pasti terkena
          peringatan "aktivitas yang tidak biasa". Aturannya:
        </p>
        <ul>
          <li>Akun Flow baru berstatus <b>New</b>. Klik <b>Start Warm-up</b>, lalu selama 1–2 hari pakai akun itu secara manual: buka Flow dan buat 1–2 generasi dengan tangan per hari.</li>
          <li>Sesudah itu klik <b>Mark as Ready</b>. Hanya akun <b>Ready</b> yang boleh menjalankan job — yang lain ditolak worker dengan <code>account_not_ready</code>.</li>
          <li>Akun yang terkena peringatan otomatis <b>dikarantina</b>. Tunggu minimal 24 jam, buat satu generasi manual yang berhasil, lalu lepaskan dari panel Otomasi AI bagian Status Akun &amp; Job.</li>
          <li>Jangan memindahkan akun antar-komputer dan jangan memakai VPN — IP yang berganti-ganti terlihat seperti akun dibajak. Satu akun, satu mesin, satu IP stabil.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">PANEL OTOMASI AI</div>
        <ul>
          <li><b>Koneksi API</b> — alamat API lokal dan <b>token</b>. Token adalah kunci kendali aplikasi ini: jangan bagikan ke siapa pun. <b>Regenerate</b> mengganti token dan mematikan yang lama seketika.</li>
          <li><b>Folder Hasil</b> — tempat hasil job dan file log <code>akariu-log-*.txt</code> tersimpan.</li>
          <li><b>Default Gambar / Video</b> — model, rasio, resolusi, durasi, jumlah. Nilai pada job selalu menang atas default panel.</li>
          <li><b>Kredit Flow</b> — setiap job membaca biaya generate dan sisa kredit akun dari halaman Flow; sisa kredit tampil di panel ini dan di kartu akun. Bila biaya melebihi sisa, job berhenti sebelum generate. Job juga bisa dikirim tanpa akun (<code>account_id: "auto"</code>) untuk dipilihkan akun yang kreditnya cukup.</li>
          <li><b>Tempo &amp; Batas Aman</b> — bawaan yang terbukti aman: jeda acak 3–8 menit antar-job per akun, maks 10 job per akun per hari, akun bergiliran. Di seksi yang sama ada saklar menunggu job selesai 100% sebelum lanjut, unduh hasil otomatis, dan simpan file log job. Menaikkan angka tempo menaikkan risiko pembatasan Google.</li>
          <li><b>Selama job berjalan</b>: aplikasi tetap berjalan dan jendelanya tetap terlihat di layar — jangan diminimize, layar jangan mati, komputer jangan tidur.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">PRODUKSI BATCH</div>
        <p>Format folder produksi — satu subfolder = satu video:</p>
        <pre className="guide-pre">{"D:\\batch-video\\\n  video-01\\\n    01_frame-awal.png\n    02_model-karakter.png\n    03_produk.png\n    04_storyboard.png\n    prompt.txt\n  video-02\\\n    ..."}</pre>
        <ul>
          <li>Awalan nomor gambar menjadi urutan referensi di Flow ("referensi image 1", "referensi image 2", dst.) — jangan sampai tertukar.</li>
          <li><code>prompt.txt</code> berisi prompt video subfolder itu. Nama file boleh sama antar-subfolder; skrip pengirim menanganinya dengan aman.</li>
        </ul>
        <p>Belum punya skrip pengirimnya? Unduh di sini dan simpan di tempat yang mudah dijangkau (misalnya folder pengguna Anda):</p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onDownloadScript}>{scriptSaved ? "Tersimpan!" : "Unduh Kirim-BatchAssets.ps1"}</button>
        </div>
        <p>Menjalankan pengirim (<code>Kirim-BatchAssets.ps1</code>) dari PowerShell:</p>
        <pre className="guide-pre">{"Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass\n.\\Kirim-BatchAssets.ps1"}</pre>
        <p>Perintah pertama cukup sekali per jendela PowerShell. Skrip mengirim satu job pada satu waktu dan menunggu hasilnya — jangan menjalankan dua pengirim sekaligus. Tambahkan <code>-PilihOtomatis</code> agar akun tiap job dipilihkan aplikasi berdasar sisa kredit. Tambahkan <code>-PilihFolder "Segmen_01"</code> untuk memproses hanya folder tertentu (beberapa nama dipisahkan koma). Contoh gabungan: <code>.\Kirim-BatchAssets.ps1 -PilihOtomatis -PilihFolder "Segmen_01"</code>.</p>
        <p>Untuk <strong>Google Vids</strong> ada pengirim pasangannya, <code>Kirim-BatchVids.ps1</code> — pola foldernya sama (satu subfolder = satu klip, ada <code>prompt.txt</code>), tetapi bahannya <strong>maksimal 3 gambar</strong> dan kuota Vids dihitung per detik (akun gratis 60 detik/hari). Akun yang dipakai harus akun Vids (mesin Bersih/Otomatis). Hasil tiba sebagai <code>vids-&lt;jobid&gt;.mp4</code> di folder hasil.</p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onDownloadVidsScript}>{vidsScriptSaved ? "Tersimpan!" : "Unduh Kirim-BatchVids.ps1"}</button>
        </div>
        <p>Menjalankannya sama persis, dari PowerShell di folder skrip itu:</p>
        <pre className="guide-pre">{"Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass\n.\\Kirim-BatchVids.ps1 -TestOnly"}</pre>
        <p><code>-TestOnly</code> hanya mengirim folder pertama — pakai untuk uji pertama. Pilihan lain: <code>-PilihFolder "Segmen_01"</code>, <code>-Durasi 15</code>, <code>-Rasio "16:9"</code>, <code>-Resolusi "1080p"</code> (1080p hanya akun Pro), <code>-Akun "NamaAkun"</code> untuk akun Vids tertentu (bawaan: dipilihkan otomatis).</p>
      </section>

      <section>
        <div className="eyebrow panel-title">SKRIP BATCH PYTHON SIAP PAKAI</div>
        <p>Alternatif tanpa agen AI dan tanpa PowerShell: satu berkas Python, satu perintah, dipakai terus-terusan. Unduh kedua berkas ini ke folder yang sama (misalnya <code>D:\\batch-flow</code>):</p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onDownloadPyScript}>{pyScriptSaved ? "Tersimpan!" : "Unduh batch-flow.py"}</button>
          <button className="primary" onClick={onDownloadBat}>{batSaved ? "Tersimpan!" : "Unduh JALANKAN.bat"}</button>
        </div>
        <p><b>Syarat di PC:</b> AkariuMulti terpasang dengan lisensi berbayar aktif (Otomasi AI terbuka), akun Flow sudah ditambahkan + login + berstatus Ready, dan <b>Python 3</b> terpasang (gratis dari python.org; saat memasang centang "Add python.exe to PATH"). Node.js tidak perlu. Skrip berjalan lokal di PC yang sama dengan aplikasi, jadi Akses Jarak Jauh/Tailscale tidak diperlukan.</p>
        <p>Persiapan sekali saja — buka <code>batch-flow.py</code> dengan Notepad, isi blok <b>SETELAN</b> di bagian paling atas:</p>
        <ul>
          <li><code>TOKEN</code> — token API Anda: panel Otomasi AI, bagian Koneksi API, tombol Salin. Rahasia; sesudah terisi berkas ini jangan dibagikan.</li>
          <li><code>FOLDER_BAHAN</code> — folder berisi subfolder segmen (gambar 01/02/03 + <code>prompt.txt</code>), misalnya <code>D:\\batch-video\\STORYBOARD</code>.</li>
          <li><code>FOLDER_HASIL</code> — folder tujuan video jadi; samakan dengan Folder Hasil di panel Otomasi AI.</li>
          <li><code>AKUN_ROTASI</code> — nama akun Flow <b>persis seperti nama akun yang Anda tambahkan di aplikasi</b>, dipakai bergiliran satu job per akun. Beri tanda <code>#</code> di depan nama untuk melewati akun (misalnya sedang karantina); hapus <code>#</code> untuk memakainya lagi.</li>
          <li>Bahan <b>hanya <code>prompt.txt</code></b> tanpa gambar juga dikenali otomatis: menjadi job <b>text-to-video</b>. Untuk <b>text-to-image</b>, tulis baris pertama prompt persis <code>/mode:text_to_image</code> (baris itu tidak ikut terkirim); model gambar mengikuti default panel. Folder bergambar tetap assets-to-video seperti biasa.</li>
        </ul>
        <p>Sesudah itu setiap kali jalan cukup <b>klik dua kali <code>JALANKAN.bat</code></b> (perlu Python 3 terpasang). Skrip membaca semua segmen di folder bahan, menjalankan job bergiliran antar akun (Omni 1.2 Flash, 720p, 8 detik), melewati akun yang kehabisan kredit secara otomatis, mencatat segmen yang sudah selesai agar jalan berikutnya hanya memproses bahan baru, dan berhenti sendiri bila dua kegagalan berturut-turut atau ada satu peringatan akun. Syarat saat jalan sama: jendela aplikasi terlihat, layar menyala, PC tidak tidur.</p>
      </section>

      <section>
        <div className="eyebrow panel-title">AKSES JARAK JAUH (TAILSCALE)</div>
        <p>Urutan lengkapnya — contoh memakai VPS Windows yang diakses lewat RDP (untuk PC di rumah, urutannya sama). Penjual tidak mempunyai akses apa pun ke akun, token, atau data Anda; setiap pembeli memasangkan agennya sendiri.</p>
        <ol>
          <li><b>Tahap A — di VPS, lewat RDP (sekali saja).</b> Pasang AkariuMulti, aktifkan lisensi berbayar, tambahkan akun Flow, login Google satu per satu, dan panaskan akun baru. Atur panel Otomasi AI: folder hasil, default, tempo aman.</li>
          <li>Pasang <b>Tailscale</b> di VPS (paket Personal gratis cukup) dan masuk dengan akun Tailscale Anda. VPS mendapat <b>nama perangkat</b> dan <b>alamat IP berawalan 100.</b> — catat alamat IP-nya.</li>
          <li>Aktifkan <b>Akses Jarak Jauh</b> di panel Otomasi AI, lalu <b>mulai ulang aplikasi</b>.</li>
          <li>Buat aturan <b>Windows Firewall</b> di VPS — PowerShell sebagai Administrator, satu baris: <code>New-NetFirewallRule -DisplayName "AkariuMulti API (Tailscale)" -Direction Inbound -Protocol TCP -LocalPort 8765 -RemoteAddress 100.64.0.0/10 -Action Allow</code>. Langkah ini paling sering terlewat; tanpa aturan ini koneksi agen akan timeout.</li>
          <li>Atur VPS agar tidak tidur, sesi desktop tetap hidup, dan aplikasi tetap berjalan dengan jendela terlihat. Sesudah tahap ini, RDP hanya dibuka lagi untuk login Google dan pemanasan akun.</li>
          <li><b>Tahap B — di konsol Tailscale (admin.tailscale.com).</b> Buka Access controls, lalu JSON editor; ganti isinya dengan kebijakan berikut (ganti IP dengan alamat VPS dari langkah 2), lalu simpan:
            <pre className="guide-pre">{`{
  "tagOwners": { "tag:agenai": ["autogroup:admin"] },
  "hosts": { "pc-akariu": "<IP_TAILSCALE_PC>" },
  "acls": [
    { "action": "accept", "src": ["autogroup:member"], "dst": ["autogroup:self:*"] },
    { "action": "accept", "src": ["tag:agenai"], "dst": ["pc-akariu:8765"] }
  ]
}`}</pre>
          </li>
          <li>Masukkan perangkat agen AI Anda ke jaringan yang sama dan setujui perangkatnya di menu Machines.</li>
          <li>Di menu Machines, buka perangkat agen itu, Edit ACL tags, pasang tag <code>agenai</code>. Nama tag bebas selama sama persis dengan kebijakan — yang dibatasi adalah perangkatnya, jadi ini berlaku untuk agen AI apa pun. Agen kedua dan seterusnya cukup memakai tag yang sama; aturan tidak perlu diubah.</li>
          <li><b>Tahap C — token dan uji pertama.</b> Salin token API dari panel bagian Koneksi API, lalu berikan ke agen Anda tiga hal: alamat <code>http://&lt;IP_VPS&gt;:8765</code>, token itu, dan lembar Instruksi Agen AI dari halaman ini. Token adalah rahasia; dapat dicabut kapan saja lewat Regenerate.</li>
          <li>Minta agen memeriksa <code>GET /health</code> — jawaban status ok dan <code>automation_unlocked: true</code> berarti jembatan hidup. Lanjutkan satu job gambar murah di akun Ready dan pastikan berkas hasil tiba di folder hasil VPS. Selesai: produksi berikutnya cukup diperintah dari chat.</li>
        </ol>
      </section>

      <section>
        <div className="eyebrow panel-title">INSTRUKSI UNTUK AGEN AI ANDA</div>
        <p>
          Salin teks di bawah ini dan tempelkan ke agen AI Anda (Muse atau
          agen lain yang mampu memanggil HTTP), sesudah mengisi alamat PC dan
          token Anda di bagian atasnya. Isinya: endpoint API, format job,
          aturan aman, dan cara membaca status.
        </p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onCopy}>{copied ? "Tersalin!" : "Salin Instruksi Agen AI"}</button>
        </div>
        <pre className="guide-pre">{AGENT_INSTRUCTIONS}</pre>
      </section>

      <section>
        <div className="eyebrow panel-title">STATUS &amp; PEMECAHAN MASALAH</div>
        <ul>
          <li><code>account_not_ready</code> — akun belum Ready. Panaskan manual, lalu Mark as Ready.</li>
          <li><code>account_quarantined</code> / <code>account_warned</code> — akun terkena peringatan Google. Tunggu minimal 24 jam, generate manual berhasil, lepas karantina dari panel.</li>
          <li><code>daily_cap_reached</code> — batas harian akun tercapai. Pakai akun Ready lain atau tunggu besok.</li>
          <li><code>insufficient_credits</code> — biaya job melebihi sisa kredit Flow akun itu; job berhenti sebelum generate, kredit tidak terbuang. Pakai akun lain atau tunggu refresh kredit (jamnya terlihat di panel Otomasi AI).</li>
          <li><code>no_account_available</code> — pemilihan akun otomatis (<code>account_id: "auto"</code>) tidak menemukan akun Flow yang Ready dan kreditnya cukup.</li>
          <li><code>automation_locked_trial</code> — lisensi trial memakai otomasi. Beli lisensi berbayar.</li>
          <li>Hasil tidak muncul — pastikan jendela aplikasi terlihat dan layar menyala, lalu periksa file log di folder hasil.</li>
          <li>Koneksi jarak jauh timeout — periksa Tailscale tersambung, toggle aktif + aplikasi dimulai ulang, dan aturan firewall ada.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">RISIKO &amp; PRAKTIK AMAN</div>
        <p>
          Mengotomatiskan pembuatan konten dalam jumlah besar selalu membawa
          risiko pembatasan dari Google, termasuk pemblokiran akun. Pemanasan
          dan tempo aman menurunkan risiko itu secara nyata, tetapi tidak
          menghilangkannya. Gunakan akun yang Anda buat dan kendalikan
          sendiri; jangan mengejar jumlah dengan menaikkan tempo melewati
          bawaan aman. Saat melapor masalah ke penjual, sertakan versi
          aplikasi, status job, dan file log — jangan pernah mengirim kata
          sandi Google atau token API Anda ke siapa pun.
        </p>
      </section>

      <section>
        <div className="eyebrow panel-title">HAK KEKAYAAN INTELEKTUAL</div>
        <p>
          AkariuMulti — termasuk skrip otomasi dan skrip batch yang tertanam
          di dalamnya — adalah perangkat lunak proprietary milik AkariuMulti
          dan dilindungi hukum hak cipta. Lisensi Anda memberi hak untuk
          MEMAKAI aplikasi ini; lisensi tidak memberi hak untuk membongkar,
          memodifikasi, mengekstrak skrip di dalamnya, mengakali mekanisme
          lisensinya, atau mendistribusikan ulang aplikasi maupun bagian
          apa pun darinya. Salinan yang diperoleh bukan dari penjual resmi
          adalah salinan tidak berlisensi.
        </p>
      </section>
    </>
  )
}

function GuideBodyEn({ copied, onCopy, scriptSaved, onDownloadScript, vidsScriptSaved, onDownloadVidsScript, pyScriptSaved, onDownloadPyScript, batSaved, onDownloadBat }: { copied: boolean; onCopy: () => void; scriptSaved: boolean; onDownloadScript: () => void; vidsScriptSaved: boolean; onDownloadVidsScript: () => void; pyScriptSaved: boolean; onDownloadPyScript: () => void; batSaved: boolean; onDownloadBat: () => void }) {
  return (
    <>
      <section>
        <div className="eyebrow panel-title">START HERE</div>
        <p>
          AkariuMulti is a multi-account manager for any website: every
          account is a separate profile with its own web address (custom web)
          and login session. <b>AI Automation</b> is its add-on capability
          for <b>Google Flow</b> — running image/video jobs through an API,
          controllable by your own AI assistant or a batch script, with safe
          pacing and account protection. This page is only available on paid
          licenses (1 Month, 1 Year, Lifetime).
        </p>
      </section>

      <section>
        <div className="eyebrow panel-title">ACCOUNTS &amp; LOGIN</div>
        <ul>
          <li>Add accounts via <b>Add Account</b>: give it a name, then set its web address — one of the available choices or any custom web. For AI Automation, create the account with the <b>Google Flow</b> web.</li>
          <li>Login is always done <b>manually by you</b> inside that account (passwords, OTPs, and captchas are never automated). Logins are stored per profile.</li>
          <li>Flow accounts are recognized by their web address (labs.google/fx/tools/flow or flow.google.com) — your AI agent uses that address to tell Flow accounts apart from other accounts, not their names.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">MANDATORY: WARMING UP NEW FLOW ACCOUNTS</div>
        <p>
          A new Google account used for automation right away will almost
          certainly be flagged for "unusual activity". The rules:
        </p>
        <ul>
          <li>New Flow accounts have the <b>New</b> status. Click <b>Start Warm-up</b>, then for 1–2 days use the account manually: open Flow and make 1–2 generations by hand per day.</li>
          <li>After that, click <b>Mark as Ready</b>. Only <b>Ready</b> accounts may run jobs — others are refused by the worker with <code>account_not_ready</code>.</li>
          <li>An account that gets flagged is <b>quarantined</b> automatically. Wait at least 24 hours, make one successful manual generation, then release it from the AI Automation panel, Status Accounts &amp; Jobs section.</li>
          <li>Do not move accounts between computers and do not use a VPN — changing IPs looks like a hijacked account. One account, one machine, one stable IP.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">AI AUTOMATION PANEL</div>
        <ul>
          <li><b>API Connection</b> — the local API address and <b>token</b>. The token is the key that controls this app: never share it with anyone. <b>Regenerate</b> replaces the token and kills the old one instantly.</li>
          <li><b>Results Folder</b> — where job results and <code>akariu-log-*.txt</code> log files are stored.</li>
          <li><b>Image / Video Defaults</b> — model, ratio, resolution, duration, count. A value on the job always wins over the panel default.</li>
          <li><b>Flow Credits</b> — every job reads its generation cost and the account's remaining credits from the Flow page; the balance is shown in this panel and on the account card. If the cost exceeds the balance, the job stops before generating. Jobs can also be sent without an account (<code>account_id: "auto"</code>) to be assigned an account with enough credits.</li>
          <li><b>Safe Pacing &amp; Limits</b> — proven-safe defaults: a random 3–8 minute gap between jobs per account, max 10 jobs per account per day, accounts take turns. The same section holds the switches to wait until a job is 100% done before continuing, to download results automatically, and to save job log files. Raising the pacing numbers raises the risk of Google restrictions.</li>
          <li><b>While a job runs</b>: keep the app running and its window visible on screen — do not minimize it, let the screen sleep, or let the computer sleep.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">BATCH PRODUCTION</div>
        <p>The production folder format — one subfolder = one video:</p>
        <pre className="guide-pre">{"D:\\batch-video\\\n  video-01\\\n    01_frame-awal.png\n    02_model-karakter.png\n    03_produk.png\n    04_storyboard.png\n    prompt.txt\n  video-02\\\n    ..."}</pre>
        <ul>
          <li>The image number prefixes become the reference order in Flow ("referensi image 1", "referensi image 2", etc.) — do not mix them up.</li>
          <li><code>prompt.txt</code> holds that subfolder's video prompt. Filenames may repeat across subfolders; the sender script handles that safely.</li>
        </ul>
        <p>Don't have the sender script yet? Download it here and save it somewhere easy to reach (for example your user folder):</p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onDownloadScript}>{scriptSaved ? "Saved!" : "Download Kirim-BatchAssets.ps1"}</button>
        </div>
        <p>Running the sender (<code>Kirim-BatchAssets.ps1</code>) from PowerShell:</p>
        <pre className="guide-pre">{"Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass\n.\\Kirim-BatchAssets.ps1"}</pre>
        <p>The first command is needed only once per PowerShell window. The script sends one job at a time and waits for its result — never run two senders at once. Add <code>-PilihOtomatis</code> to let the app pick the account for each job by remaining credits. Add <code>-PilihFolder "Segmen_01"</code> to process only specific folders (separate multiple names with commas). Combined example: <code>.\Kirim-BatchAssets.ps1 -PilihOtomatis -PilihFolder "Segmen_01"</code>.</p>
        <p>For <strong>Google Vids</strong> there is a matching sender, <code>Kirim-BatchVids.ps1</code> — the folder pattern is the same (one subfolder = one clip, with a <code>prompt.txt</code>), but materials are <strong>at most 3 images</strong> and Vids quota is counted in seconds (free accounts: 60 seconds/day). The account must be a Vids account (Bersih/Otomatis engine). Results arrive as <code>vids-&lt;jobid&gt;.mp4</code> in the result folder.</p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onDownloadVidsScript}>{vidsScriptSaved ? "Saved!" : "Download Kirim-BatchVids.ps1"}</button>
        </div>
        <p>Running it is exactly the same, from PowerShell in that script's folder:</p>
        <pre className="guide-pre">{"Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass\n.\\Kirim-BatchVids.ps1 -TestOnly"}</pre>
        <p><code>-TestOnly</code> sends only the first folder — use it for your first test. Other options: <code>-PilihFolder "Segmen_01"</code>, <code>-Durasi 15</code>, <code>-Rasio "16:9"</code>, <code>-Resolusi "1080p"</code> (1080p is Pro accounts only), <code>-Akun "AccountName"</code> for a specific Vids account (default: picked automatically).</p>
      </section>

      <section>
        <div className="eyebrow panel-title">READY-TO-RUN PYTHON BATCH SCRIPT</div>
        <p>An alternative with no AI agent and no PowerShell: one Python file, one command, reused over and over. Download both files into the same folder (for example <code>D:\\batch-flow</code>):</p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onDownloadPyScript}>{pyScriptSaved ? "Saved!" : "Download batch-flow.py"}</button>
          <button className="primary" onClick={onDownloadBat}>{batSaved ? "Saved!" : "Download JALANKAN.bat"}</button>
        </div>
        <p><b>PC requirements:</b> AkariuMulti installed with an active paid license (AI Automation unlocked), Flow accounts added + logged in + Ready, and <b>Python 3</b> installed (free from python.org; tick "Add python.exe to PATH" while installing). Node.js is not needed. The script runs locally on the same PC as the app, so Remote Access/Tailscale is not required.</p>
        <p>One-time setup — open <code>batch-flow.py</code> in Notepad and fill in the <b>SETELAN</b> (settings) block at the very top:</p>
        <ul>
          <li><code>TOKEN</code> — your API token: AI Automation panel, API Connection section, Copy button. It is a secret; once filled in, do not share the file.</li>
          <li><code>FOLDER_BAHAN</code> — the folder holding segment subfolders (images 01/02/03 + <code>prompt.txt</code>), for example <code>D:\\batch-video\\STORYBOARD</code>.</li>
          <li><code>FOLDER_HASIL</code> — the destination folder for finished videos; match it to the Results Folder in the AI Automation panel.</li>
          <li><code>AKUN_ROTASI</code> — Flow account names <b>exactly as you added them in the app</b>, used in rotation one job per account. Put a <code>#</code> in front of a name to skip that account (for example while quarantined); remove the <code>#</code> to use it again.</li>
          <li>Materials with <b>only <code>prompt.txt</code></b> and no images are recognized automatically too: they become <b>text-to-video</b> jobs. For <b>text-to-image</b>, make the first prompt line exactly <code>/mode:text_to_image</code> (that line is not sent); the image model follows the panel default. Folders with images stay assets-to-video as usual.</li>
        </ul>
        <p>After that, each run is just a <b>double-click on <code>JALANKAN.bat</code></b> (Python 3 must be installed). The script reads every segment in the materials folder, runs jobs rotating across accounts (Omni 1.2 Flash, 720p, 8 seconds), automatically skips accounts that run out of credits, records finished segments so the next run only processes new materials, and stops by itself after two consecutive failures or a single account warning. The running conditions are the same: app window visible, screen on, PC awake.</p>
      </section>

      <section>
        <div className="eyebrow panel-title">REMOTE ACCESS (TAILSCALE)</div>
        <p>The full sequence — the example uses a Windows VPS reached over RDP (for a home PC, the sequence is the same). The seller has no access whatsoever to your accounts, token, or data; every buyer pairs their own agent.</p>
        <ol>
          <li><b>Phase A — on the VPS, over RDP (once).</b> Install AkariuMulti, activate a paid license, add your Flow accounts, log in to Google one by one, and warm up new accounts. Set the AI Automation panel: results folder, defaults, safe pacing.</li>
          <li>Install <b>Tailscale</b> on the VPS (the free Personal plan is enough) and sign in with your Tailscale account. The VPS gets a <b>device name</b> and an <b>IP address starting with 100.</b> — note the IP address down.</li>
          <li>Turn on <b>Remote Access</b> in the AI Automation panel, then <b>restart the app</b>.</li>
          <li>Create the <b>Windows Firewall</b> rule on the VPS — PowerShell as Administrator, one line: <code>New-NetFirewallRule -DisplayName "AkariuMulti API (Tailscale)" -Direction Inbound -Protocol TCP -LocalPort 8765 -RemoteAddress 100.64.0.0/10 -Action Allow</code>. This step is the one most often missed; without it the agent's connection will time out.</li>
          <li>Set the VPS to never sleep, keep the desktop session alive, and keep the app running with its window visible. After this phase, RDP is only needed again for Google logins and account warm-ups.</li>
          <li><b>Phase B — in the Tailscale console (admin.tailscale.com).</b> Open Access controls, then the JSON editor; replace its contents with the policy below (replace the IP with the VPS address from step 2), then save:
            <pre className="guide-pre">{`{
  "tagOwners": { "tag:agenai": ["autogroup:admin"] },
  "hosts": { "pc-akariu": "<IP_TAILSCALE_PC>" },
  "acls": [
    { "action": "accept", "src": ["autogroup:member"], "dst": ["autogroup:self:*"] },
    { "action": "accept", "src": ["tag:agenai"], "dst": ["pc-akariu:8765"] }
  ]
}`}</pre>
          </li>
          <li>Bring your AI agent's device onto the same network and approve the device under Machines.</li>
          <li>Under Machines, open that agent device, Edit ACL tags, and apply the <code>agenai</code> tag. The tag name is free as long as it matches the policy exactly — the restriction is on the device, so this works for any AI agent. A second agent and beyond simply use the same tag; the rules do not need to change.</li>
          <li><b>Phase C — token and first test.</b> Copy the API token from the panel's API Connection section, then give your agent three things: the address <code>http://&lt;VPS_IP&gt;:8765</code>, that token, and the AI Agent Instruction sheet from this page. The token is a secret; it can be revoked at any time via Regenerate.</li>
          <li>Ask the agent to check <code>GET /health</code> — a status ok answer with <code>automation_unlocked: true</code> means the bridge is alive. Continue with one cheap image job on a Ready account and make sure the result file arrives in the VPS results folder. Done: from then on, production is ordered from chat.</li>
        </ol>
      </section>

      <section>
        <div className="eyebrow panel-title">INSTRUCTIONS FOR YOUR AI AGENT</div>
        <p>
          Copy the text below and paste it to your AI agent (Muse or any
          other agent that can call HTTP), after filling in your PC address
          and token at the top. It contains: the API endpoints, the job
          format, the safety rules, and how to read status.
        </p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onCopy}>{copied ? "Copied!" : "Copy AI Agent Instructions"}</button>
        </div>
        <pre className="guide-pre">{AGENT_INSTRUCTIONS_EN}</pre>
      </section>

      <section>
        <div className="eyebrow panel-title">STATUS &amp; TROUBLESHOOTING</div>
        <ul>
          <li><code>account_not_ready</code> — the account is not Ready yet. Warm it up manually, then Mark as Ready.</li>
          <li><code>account_quarantined</code> / <code>account_warned</code> — the account was flagged by Google. Wait at least 24 hours, make a successful manual generation, release the quarantine from the panel.</li>
          <li><code>daily_cap_reached</code> — the account's daily cap is reached. Use another Ready account or wait until tomorrow.</li>
          <li><code>insufficient_credits</code> — the job's cost exceeds that account's remaining Flow credits; the job stopped before generating, no credits burned. Use another account or wait for the credit refresh (its time is shown in the AI Automation panel).</li>
          <li><code>no_account_available</code> — automatic account selection (<code>account_id: "auto"</code>) found no Flow account that is Ready with enough credits.</li>
          <li><code>automation_locked_trial</code> — a trial license is using automation. Buy a paid license.</li>
          <li>No result appears — make sure the app window is visible and the screen is on, then check the log file in the results folder.</li>
          <li>Remote connection times out — check Tailscale is connected, the toggle is on + the app was restarted, and the firewall rule exists.</li>
        </ul>
      </section>

      <section>
        <div className="eyebrow panel-title">RISKS &amp; SAFE PRACTICES</div>
        <p>
          Automating content creation at volume always carries a risk of
          restrictions from Google, including account bans. Warm-up and safe
          pacing reduce that risk substantially, but do not eliminate it. Use
          accounts you created and control yourself; do not chase volume by
          raising the pacing beyond the safe defaults. When reporting a
          problem to the seller, include the app version, the job status, and
          the log file — never send your Google password or API token to
          anyone.
        </p>
      </section>

      <section>
        <div className="eyebrow panel-title">INTELLECTUAL PROPERTY</div>
        <p>
          AkariuMulti — including the automation and batch scripts embedded
          in it — is proprietary software owned by AkariuMulti and protected
          by copyright law. Your license grants you the right to USE this
          application; it does not grant any right to reverse engineer,
          modify, or extract the scripts inside it, to circumvent its
          licensing mechanisms, or to redistribute the application or any
          part of it. A copy obtained from anyone other than the official
          seller is an unlicensed copy.
        </p>
      </section>
    </>
  )
}

function GuidePage() {
  const [copied, setCopied] = useState(false)
  const [lang, setLang] = useState<string>(() => {
    try { return localStorage.getItem("akariumulti-guide-lang") || "id" } catch { return "id" }
  })
  const en = lang === "en"
  const switchLang = (l: string) => {
    setLang(l)
    try { localStorage.setItem("akariumulti-guide-lang", l) } catch { /* abaikan */ }
  }
  const copyInstructions = async () => {
    try {
      await navigator.clipboard.writeText(en ? AGENT_INSTRUCTIONS_EN : AGENT_INSTRUCTIONS)
      setCopied(true)
      setTimeout(() => setCopied(false), 2500)
    } catch {
      setCopied(false)
    }
  }
  const [scriptSaved, setScriptSaved] = useState(false)
  const [vidsScriptSaved, setVidsScriptSaved] = useState(false)
  const [pyScriptSaved, setPyScriptSaved] = useState(false)
  const [batSaved, setBatSaved] = useState(false)
  const downloadPyScript = async () => {
    try {
      const path = await saveFileDialog({ defaultPath: "batch-flow.py", filters: [{ name: "Python Script", extensions: ["py"] }] })
      if (!path) return
      await invoke("save_batch_flow_script", { path })
      setPyScriptSaved(true)
      setTimeout(() => setPyScriptSaved(false), 2500)
    } catch {
      setPyScriptSaved(false)
    }
  }
  const downloadBat = async () => {
    try {
      const path = await saveFileDialog({ defaultPath: "JALANKAN.bat", filters: [{ name: "Batch File", extensions: ["bat"] }] })
      if (!path) return
      await invoke("save_batch_flow_launcher", { path })
      setBatSaved(true)
      setTimeout(() => setBatSaved(false), 2500)
    } catch {
      setBatSaved(false)
    }
  }
  const downloadVidsScript = async () => {
    try {
      const path = await saveFileDialog({ defaultPath: "Kirim-BatchVids.ps1", filters: [{ name: "PowerShell Script", extensions: ["ps1"] }] })
      if (!path) return
      await invoke("save_vids_batch_script", { path })
      setVidsScriptSaved(true)
      setTimeout(() => setVidsScriptSaved(false), 2500)
    } catch {
      setVidsScriptSaved(false)
    }
  }
  const downloadScript = async () => {
    try {
      const path = await saveFileDialog({ defaultPath: "Kirim-BatchAssets.ps1", filters: [{ name: "PowerShell Script", extensions: ["ps1"] }] })
      if (!path) return
      await invoke("save_batch_script", { path })
      setScriptSaved(true)
      setTimeout(() => setScriptSaved(false), 2500)
    } catch {
      setScriptSaved(false)
    }
  }
  return (
    <div className="settings guide">
      <section>
        <div className="eyebrow panel-title">{en ? "LANGUAGE" : "BAHASA"}</div>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className={en ? undefined : "primary"} onClick={() => switchLang("id")}>Bahasa Indonesia</button>
          <button className={en ? "primary" : undefined} onClick={() => switchLang("en")}>English</button>
        </div>
      </section>
      {en ? <GuideBodyEn copied={copied} onCopy={copyInstructions} scriptSaved={scriptSaved} onDownloadScript={downloadScript} vidsScriptSaved={vidsScriptSaved} onDownloadVidsScript={downloadVidsScript} pyScriptSaved={pyScriptSaved} onDownloadPyScript={downloadPyScript} batSaved={batSaved} onDownloadBat={downloadBat} /> : <GuideBodyId copied={copied} onCopy={copyInstructions} scriptSaved={scriptSaved} onDownloadScript={downloadScript} vidsScriptSaved={vidsScriptSaved} onDownloadVidsScript={downloadVidsScript} pyScriptSaved={pyScriptSaved} onDownloadPyScript={downloadPyScript} batSaved={batSaved} onDownloadBat={downloadBat} />}
    </div>
  )
}

function AutomationLocked({ onBuy }: { onBuy: () => void }) {
  return (
    <div className="settings">
      <section>
        <div className="eyebrow panel-title">OTOMASI AI</div>
        <h2 style={{ marginTop: "10px" }}>Otomasi AI terkunci di Free Trial</h2>
        <p style={{ lineHeight: 1.6 }}>
          Panel Otomasi AI — koneksi API untuk asisten AI, default job, tempo
          &amp; batas aman, dan akses jarak jauh — tersedia di lisensi berbayar
          (1 Bulan, 1 Tahun, Lifetime). Selama Free Trial, AkariuMulti tetap
          dapat dipakai untuk mengelola akun dan membuka Google Flow secara
          manual.
        </p>
        <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
          <button className="primary" onClick={onBuy}>Buy License</button>
        </div>
      </section>
    </div>
  )
}

function AutomationPage() {
  const [settings, setSettings] = useState<AutomationSettings | null>(null)
  const [token, setToken] = useState("")
  const [health, setHealth] = useState<string>("memeriksa...")
  const [saved, setSaved] = useState(false)
  const [error, setError] = useState("")
  const [confirmRegen, setConfirmRegen] = useState(false)
  const [copied, setCopied] = useState(false)
  const [quarantine, setQuarantine] = useState<QuarantineEntry[]>([])
  const [credits, setCredits] = useState<CreditEntry[]>([])
  const [recentJobs, setRecentJobs] = useState<JobSummary[]>([])
  const [accountNames, setAccountNames] = useState<Record<string, string>>({})

  const loadStatus = (tok: string) => {
    invoke<QuarantineEntry[]>("get_quarantine_list")
      .then((list) => setQuarantine(list))
      .catch(() => {})
    invoke<CreditEntry[]>("get_credits_list")
      .then((list) => setCredits(list))
      .catch(() => {})
    if (!tok) return
    const headers = { Authorization: `Bearer ${tok}` }
    fetch("http://127.0.0.1:8765/jobs", { headers })
      .then((r) => r.json())
      .then((j) => setRecentJobs(Array.isArray(j.jobs) ? j.jobs.slice(-8).reverse() : []))
      .catch(() => {})
    fetch("http://127.0.0.1:8765/accounts", { headers })
      .then((r) => r.json())
      .then((j) => {
        const map: Record<string, string> = {}
        if (Array.isArray(j.accounts)) {
          j.accounts.forEach((a: { id: string; name: string }) => {
            map[a.id] = a.name
          })
        }
        setAccountNames(map)
      })
      .catch(() => {})
  }
  const releaseQuarantine = (accountId: string) => {
    invoke("release_account_quarantine", { accountId })
      .then(() => loadStatus(token))
      .catch((e) => setError(String(e)))
  }

  useEffect(() => {
    invoke<AutomationSettings>("load_automation_settings")
      .then((s) => setSettings(s))
      .catch((e) => setError(String(e)))
    invoke<string>("get_api_token")
      .then((t) => {
        setToken(t)
        loadStatus(t)
      })
      .catch(() => setToken(""))
    fetch("http://127.0.0.1:8765/health")
      .then((r) => r.json())
      .then((j) => setHealth(j && j.status === "ok" ? `aktif (v${j.version})` : "tidak dikenal"))
      .catch(() => setHealth("tidak terjangkau"))
  }, [])

  if (!settings) {
    return (
      <div className="settings">
        <section>
          <div>
            <div className="eyebrow panel-title">OTOMASI AI</div>
            <h2>Memuat setelan...</h2>
            {error && <p className="dialog-error">{error}</p>}
          </div>
        </section>
      </div>
    )
  }

  const upd = (patch: Partial<AutomationSettings>) => {
    setSettings({ ...settings, ...patch })
    setSaved(false)
  }
  const num = (v: string, fallback: number) => {
    const n = parseInt(v, 10)
    return Number.isFinite(n) && n >= 0 ? n : fallback
  }
  const save = () => {
    invoke("save_automation_settings", { settings })
      .then(() => {
        setSaved(true)
        setError("")
      })
      .catch((e) => setError(String(e)))
  }
  const copyToken = () => {
    if (!token) return
    navigator.clipboard
      .writeText(token)
      .then(() => {
        setCopied(true)
        setTimeout(() => setCopied(false), 2000)
      })
      .catch(() => setError("gagal menyalin token"))
  }
  const pickFolder = () => {
    openFolderDialog({ directory: true, multiple: false, title: "Pilih folder hasil Flow" })
      .then((picked) => {
        if (typeof picked === "string") upd({ downloads_dir: picked })
      })
      .catch((e) => setError(String(e)))
  }
  const regen = () => {
    invoke<string>("regenerate_api_token")
      .then((t) => {
        setToken(t)
        setConfirmRegen(false)
        setError("")
      })
      .catch((e) => setError(String(e)))
  }

  return (
    <div className="settings">
      <section>
        <div>
          <div className="eyebrow panel-title">KONEKSI API</div>
          <h2>API lokal untuk asisten AI</h2>
          <p>
            Alamat: http://127.0.0.1:8765 — status: {health}. Berikan alamat
            ini dan token di bawah kepada asisten AI Anda satu kali; ia yang
            akan menjalankan job Flow dari chat.
          </p>
          <label style={AUTO_LABEL_STYLE}>Token API</label>
          <input readOnly value={token} style={AUTO_INPUT_STYLE} />
          <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
            <button className="secondary" onClick={copyToken}>
              {copied ? "Tersalin ✓" : "Salin token"}
            </button>
            {confirmRegen ? (
              <>
                <button className="danger" onClick={regen}>
                  Ya, buat token baru
                </button>
                <button className="secondary" onClick={() => setConfirmRegen(false)}>
                  Batal
                </button>
              </>
            ) : (
              <button className="secondary" onClick={() => setConfirmRegen(true)}>
                Regenerasi token
              </button>
            )}
          </div>
          {confirmRegen && (
            <p>Token lama langsung berhenti berlaku. Asisten AI yang sudah terhubung harus diberi token baru.</p>
          )}
        </div>
        <span className="badge">{health.startsWith("aktif") ? "API AKTIF" : "API MATI"}</span>
      </section>

      <section>
        <div>
          <div className="eyebrow panel-title">FOLDER HASIL</div>
          <h2>Tempat menyimpan hasil Flow</h2>
          <p>
            Semua unduhan dari WebView (video/gambar Flow) masuk ke folder
            ini. Kosongkan untuk memakai folder bawaan aplikasi.
          </p>
          <label style={AUTO_LABEL_STYLE}>Folder hasil (jalur lengkap)</label>
          <input
            value={settings.downloads_dir}
            onChange={(e) => upd({ downloads_dir: e.target.value })}
            placeholder="Contoh: D:\\Hasil Flow"
            style={AUTO_INPUT_STYLE}
          />
          <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
            <button className="secondary" onClick={pickFolder}>
              Pilih folder...
            </button>
          </div>
        </div>
      </section>

      <section>
        <div>
          <div className="eyebrow panel-title">DEFAULT GAMBAR</div>
          <h2>Default job gambar</h2>
          <p>Dipakai bila job dari chat tidak menyebut model/rasio/jumlah.</p>
          <label style={AUTO_LABEL_STYLE}>Model</label>
          <select value={settings.img_model} onChange={(e) => upd({ img_model: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option>Nano Banana 2 Lite</option>
            <option>Nano Banana 2.1</option>
            <option>Nano Banana 3</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Rasio</label>
          <select value={settings.img_ratio} onChange={(e) => upd({ img_ratio: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option>16:9</option>
            <option>4:3</option>
            <option>1:1</option>
            <option>3:4</option>
            <option>9:16</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Jumlah hasil</label>
          <select value={settings.img_count} onChange={(e) => upd({ img_count: num(e.target.value, 1) })} style={AUTO_INPUT_STYLE}>
            <option value={1}>x1</option>
            <option value={2}>x2</option>
            <option value={3}>x3</option>
            <option value={4}>x4</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Resolusi unduhan</label>
          <select value={settings.img_download_resolution} onChange={(e) => upd({ img_download_resolution: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option value="1K">1K (asli)</option>
            <option value="2K">2K (ditingkatkan Flow)</option>
          </select>
        </div>
      </section>

      <section>
        <div>
          <div className="eyebrow panel-title">DEFAULT VIDEO</div>
          <h2>Default job video</h2>
          <p>Dipakai bila job dari chat tidak menyebut rincian video.</p>
          <label style={AUTO_LABEL_STYLE}>Model</label>
          <select value={settings.vid_model} onChange={(e) => { const m = e.target.value; if (m !== "Omni 1.2 Flash" && settings.vid_duration > 10) { upd({ vid_model: m, vid_duration: 10 }) } else { upd({ vid_model: m }) } }} style={AUTO_INPUT_STYLE}>
            <option>Omni 1.2 Flash</option>
            <option>Veo 3.1 - Lite</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Rasio</label>
          <select value={settings.vid_ratio} onChange={(e) => upd({ vid_ratio: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option>16:9</option>
            <option>9:16</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Resolusi</label>
          <select value={settings.vid_resolution} onChange={(e) => upd({ vid_resolution: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option>360p</option>
            <option>720p</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Durasi (detik)</label>
          <select value={settings.vid_duration} onChange={(e) => upd({ vid_duration: num(e.target.value, 8) })} style={AUTO_INPUT_STYLE}>
            {[3, 4, 5, 6, 7, 8, 9, 10].map((d) => (
              <option key={d} value={d}>{d} dtk</option>
            ))}
            {[11, 12, 13, 14, 15].map((d) => (
              <option key={d} value={d} disabled={settings.vid_model !== "Omni 1.2 Flash"}>{d} dtk (Pro)</option>
            ))}
          </select>
          <p>Durasi 11–15 dtk hanya untuk Omni 1.2 Flash pada akun Pro; akun gratis berhenti di 10 dtk. Job dengan durasi di luar jangkauan akun berhenti aman dengan pesan jelas, tanpa membakar kredit.</p>
          <label style={AUTO_LABEL_STYLE}>Jumlah hasil</label>
          <select value={settings.vid_count} onChange={(e) => upd({ vid_count: num(e.target.value, 1) })} style={AUTO_INPUT_STYLE}>
            <option value={1}>x1</option>
            <option value={2}>x2</option>
            <option value={3}>x3</option>
            <option value={4}>x4</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Resolusi unduhan</label>
          <select value={settings.vid_download_resolution} onChange={(e) => upd({ vid_download_resolution: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option value="">Ukuran asli hasil generate</option>
            <option value="270p">270p</option>
            <option value="360p">360p</option>
            <option value="720p">720p</option>
            <option value="1080p">1080p (khusus akun Pro)</option>
          </select>
          <p>Pilihan unduhan mengikuti resolusi saat video dibuat; 1080p hanya muncul pada akun Pro, dan pilihan yang tidak tersedia akan jatuh ke ukuran asli.</p>
        </div>
      </section>

      <section>
        <div>
          <div className="eyebrow panel-title">DEFAULT VIDS</div>
          <h2>Default job Google Vids</h2>
          <p>Dipakai bila job klip Vids dari chat tidak menyebut rincian klip. Model selalu Omni dan hasilnya selalu 1 klip.</p>
          <label style={AUTO_LABEL_STYLE}>Durasi (detik)</label>
          <select value={settings.vids_duration} onChange={(e) => upd({ vids_duration: num(e.target.value, 10) })} style={AUTO_INPUT_STYLE}>
            {[3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15].map((d) => (
              <option key={d} value={d}>{d} dtk</option>
            ))}
          </select>
          <p>Kuota akun Vids gratis 60 detik per hari — durasi besar cepat menghabiskan kuota harian akun.</p>
          <label style={AUTO_LABEL_STYLE}>Rasio</label>
          <select value={settings.vids_ratio} onChange={(e) => upd({ vids_ratio: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option>9:16</option>
            <option>16:9</option>
          </select>
          <label style={AUTO_LABEL_STYLE}>Resolusi</label>
          <select value={settings.vids_resolution} onChange={(e) => upd({ vids_resolution: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option>720p</option>
            <option>1080p</option>
          </select>
          <p>1080p hanya akun Pro; pada akun gratis pilihan itu jatuh ke 720p.</p>
        </div>
      </section>

      <section>
        <div>
          <div className="eyebrow panel-title">TEMPO & BATAS AMAN</div>
          <h2>Lindungi akun dari pembatasan</h2>
          <p>
            Jeda acak antar-job pada akun yang sama dan batas job harian per
            akun, meniru tempo pemakaian manusia. Bawaan aman: jeda 180-480
            detik, maks 10 job/hari/akun.
          </p>
          <label style={AUTO_LABEL_STYLE}>Jeda minimum antar-job (detik)</label>
          <input type="number" min={0} value={settings.gap_min_secs} onChange={(e) => upd({ gap_min_secs: num(e.target.value, 180) })} style={AUTO_INPUT_STYLE} />
          <label style={AUTO_LABEL_STYLE}>Jeda maksimum antar-job (detik)</label>
          <input type="number" min={0} value={settings.gap_max_secs} onChange={(e) => upd({ gap_max_secs: num(e.target.value, 480) })} style={AUTO_INPUT_STYLE} />
          <label style={AUTO_LABEL_STYLE}>Maks job per akun per hari</label>
          <input type="number" min={1} value={settings.daily_cap} onChange={(e) => upd({ daily_cap: num(e.target.value, 10) })} style={AUTO_INPUT_STYLE} />
          <label style={AUTO_LABEL_STYLE}>Zoom halaman akun</label>
          <select value={Math.round((settings.page_zoom ?? 1) * 100)} onChange={(e) => upd({ page_zoom: num(e.target.value, 100) / 100 })} style={AUTO_INPUT_STYLE}>
            {[50, 60, 70, 80, 90, 100, 110, 125, 150].map((z) => (
              <option key={z} value={z}>{z}%</option>
            ))}
          </select>
          <p style={{ marginTop: "6px" }}>
            Preferensi tampilanmu untuk semua halaman akun (Flow dan Vids) —
            berguna bila aplikasi sering dipakai setengah layar. Berlaku
            untuk akun yang dibuka sesudahnya. Driver Vids dapat menurunkan
            zoom sementara selama job, lalu memulihkannya ke angka ini.
          </p>
          <label style={AUTO_LABEL_STYLE}>Mesin job Flow (video)</label>
          <select value={settings.flow_engine ?? "script"} onChange={(e) => upd({ flow_engine: e.target.value })} style={AUTO_INPUT_STYLE}>
            <option value="script">Skrip (bawaan, terbukti)</option>
            <option value="driver">Driver (klik & paste menyerupai manual)</option>
          </select>
          <p style={{ marginTop: "6px" }}>
            Driver menjalankan job assets_to_video dan text_to_video
            dengan klik, paste, dan upload tepercaya dari sisi aplikasi
            (tanpa skrip yang disuntik ke halaman Flow). Mode lain tetap
            memakai skrip. Berlaku untuk job yang dibuat sesudahnya.
          </p>
          <label style={{ display: "flex", gap: "10px", alignItems: "center", marginTop: "14px" }}>
            <input
              type="checkbox"
              checked={settings.wait_for_completion !== false}
              onChange={(e) => upd({ wait_for_completion: e.target.checked })}
            />
            <span>Tunggu job selesai 100% sebelum lanjut ke job/akun berikutnya</span>
          </label>
          <p style={{ marginTop: "6px" }}>
            Bawaan aktif dan disarankan: unduhan serta bacaan akhir job
            butuh halaman akun itu tampil; berpindah akun lebih dulu
            membuat unduhan tersendat. Matikan hanya bila paham risikonya.
          </p>
          <label style={{ display: "flex", gap: "10px", alignItems: "center", marginTop: "12px" }}>
            <input
              type="checkbox"
              checked={settings.auto_download !== false}
              onChange={(e) => upd({ auto_download: e.target.checked })}
            />
            <span>Unduh hasil otomatis</span>
          </label>
          <p style={{ marginTop: "6px" }}>
            Bila dimatikan, hasil dibiarkan di galeri Flow untuk diunduh
            manual; job dianggap selesai sesudah generate tuntas.
          </p>
          <label style={{ display: "flex", gap: "10px", alignItems: "center", marginTop: "12px" }}>
            <input
              type="checkbox"
              checked={settings.save_job_log !== false}
              onChange={(e) => upd({ save_job_log: e.target.checked })}
            />
            <span>Simpan file log job (akariu-log)</span>
          </label>
          <p style={{ marginTop: "6px" }}>
            Log adalah catatan langkah tiap job dan bahan utama
            menelusuri masalah. Bila dimatikan, folder hasil lebih
            bersih, tetapi job yang bermasalah tidak bisa ditelusuri.
          </p>
        </div>
      </section>

      <section>
        <div>
          <div className="eyebrow panel-title">AKSES JARAK JAUH</div>
          <h2>Izinkan akses via Tailscale</h2>
          <p>
            Untuk menjalankan otomasi dari VPS/mesin lain lewat jaringan
            privat Tailscale. Saklar ini disimpan sekarang; pengaktifannya
            menyusul pada tahap akses jarak jauh. Token tetap selalu wajib.
          </p>
          <label style={{ display: "flex", gap: "10px", alignItems: "center", marginTop: "12px" }}>
            <input
              type="checkbox"
              checked={settings.tailscale_enabled}
              onChange={(e) => upd({ tailscale_enabled: e.target.checked })}
            />
            <span>Izinkan via Tailscale</span>
          </label>
        </div>
        <span className="badge">{settings.tailscale_enabled ? "TERSIMPAN: IZINKAN" : "MATI"}</span>
      </section>

      <section>
        <div>
          <div className="eyebrow panel-title">STATUS AKUN & JOB</div>
          <h2>Karantina dan job terakhir</h2>
          <p>
            Akun yang terdeteksi diperingatkan Flow dikarantina otomatis —
            job untuk akun itu ditolak worker sampai karantinanya dilepas
            di sini.
          </p>
          {quarantine.length === 0 ? (
            <p>Tidak ada akun terkarantina.</p>
          ) : (
            quarantine.map((q) => (
              <div key={q.account_id} style={{ marginTop: "10px" }}>
                <p>
                  <strong>{accountNames[q.account_id] || q.account_id.slice(0, 8)}</strong>
                  {" — "}
                  {q.reason} ({new Date(q.at * 1000).toLocaleString()})
                </p>
                {q.detail && <p>{q.detail}</p>}
                <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
                  <button className="secondary" onClick={() => releaseQuarantine(q.account_id)}>
                    Lepas karantina
                  </button>
                </div>
              </div>
            ))
          )}
          <label style={AUTO_LABEL_STYLE}>Kredit Flow (bacaan terakhir)</label>
          {credits.length === 0 ? (
            <p>Belum ada bacaan kredit — kredit terbaca otomatis setiap job berjalan (biaya dari label Flow, saldo dari panel akun).</p>
          ) : (
            credits.map((c) => (
              <p key={c.account_id}>
                <strong>{accountNames[c.account_id] || c.account_id.slice(0, 8)}</strong>
                {" — sisa "}
                {c.remaining === null ? "?" : `${c.remaining} kredit`}
                {c.last_cost !== null && ` • biaya job terakhir ${c.last_cost} kredit`}
                {c.refresh && ` • refresh pukul ${c.refresh}`}
                {` • dibaca ${new Date(c.at * 1000).toLocaleString()}`}
              </p>
            ))
          )}
          <label style={AUTO_LABEL_STYLE}>Job terakhir</label>
          {recentJobs.length === 0 ? (
            <p>Belum ada job tercatat.</p>
          ) : (
            recentJobs.map((j) => (
              <p key={j.id}>
                {accountNames[j.account_id] || j.account_id.slice(0, 8)} • {j.mode} • {j.status} • {j.stage}
              </p>
            ))
          )}
          <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
            <button className="secondary" onClick={() => loadStatus(token)}>
              Muat ulang status
            </button>
          </div>
        </div>
        <span className="badge">{quarantine.length > 0 ? `${quarantine.length} TERKARANTINA` : "AMAN"}</span>
      </section>

      <section>
        <div>
          {error && <p className="dialog-error">{error}</p>}
          <div className="dialog-actions" style={{ justifyContent: "flex-start" }}>
            <button className="primary" onClick={save}>
              Simpan setelan
            </button>
            {saved && <span className="badge">TERSIMPAN ✓</span>}
          </div>
          <p>Folder hasil berlaku seketika untuk unduhan berikutnya. Default job dan tempo ditegakkan oleh worker pada tahap berikutnya.</p>
        </div>
      </section>
    </div>
  )
}

function FlowShell({
  account,
  accounts,
  fullView,
  navigatorOpen,
  onToggleFullView,
  onToggleNavigator,
  onSelectAccount,
  onBack,
}: {
  account: Account
  accounts: Account[]
  fullView: boolean
  navigatorOpen: boolean
  onToggleFullView: () => void
  onToggleNavigator: () => void
  onSelectAccount: (account: Account) => void
  onBack: () => void
}) {
  const [status, setStatus] = useState("Loading Google Flow...")
  const [toolOpen, setToolOpen] = useState(false)
  const isFlowAccount = !account.url || account.url.includes("flow.google")
  const containerRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    let cancelled = false
    // Wadah scroll layar ini adalah .content (html/body/.app terkunci
    // overflow hidden di scroll-layout.css, jadi window.scrollY selalu
    // 0). Elemen .content yang sama dipakai bergantian antar layar,
    // sehingga sisa scrollTop dari layar sebelumnya bisa terbawa masuk
    // dan menggeser rect yang diukur di bawah ini. Nolkan dulu.
    const scroller = containerRef.current?.closest(".content")
    if (scroller && scroller.scrollTop !== 0) scroller.scrollTop = 0
    const rect = containerRef.current?.getBoundingClientRect()
    if (!rect) return
    invoke("open_google_flow", {
      accountId: account.id,
      url: account.url || "https://flow.google",
      x: rect.left,
      y: rect.top,
      width: rect.width,
      height: rect.height,
    })
      .then(() => {
        if (!cancelled) setStatus("Google Flow ready")
        containerRef.current?.dispatchEvent(new Event("akariumulti-webview-ready"))
      })
      .catch((error) => {
        console.error("Google Flow WebView failed", error)
        if (!cancelled) setStatus("Unable to open Google Flow. Please try again.")
      })
    return () => {
      cancelled = true
      void invoke("close_google_flow", { accountId: account.id })
    }
  }, [account.id])
  useEffect(() => { setToolOpen(false) }, [account.id])
  useEffect(() => {
    const container = containerRef.current
    if (!container) return
    const syncBounds = () => {
      const rect = container.getBoundingClientRect()
      void invoke("resize_google_flow", { accountId: account.id, x: rect.left, y: rect.top, width: rect.width, height: rect.height })
    }
    const onReady = () => syncBounds()
    container.addEventListener("akariumulti-webview-ready", onReady)
    const observer = new ResizeObserver(syncBounds)
    observer.observe(container)
    // WebView bawaan terkunci ke jendela dan tidak mengikuti scroll
    // halaman aplikasi; tanpa ini, sekali halaman bergeser, posisi
    // WebView tertinggal dan menimpa flow-bar sampai ada resize.
    window.addEventListener("scroll", syncBounds, { passive: true })
    syncBounds()
    // ResizeObserver hanya bereaksi pada perubahan UKURAN host, bukan
    // pergeseran POSISI (mis. tinggi flow-bar berubah sesudah mount
    // karena isinya baru selesai digambar). Cek ulang berkala singkat
    // sesudah mount menutup celah itu.
    const settleTimers = [window.setTimeout(syncBounds, 400), window.setTimeout(syncBounds, 1500)]
    return () => {
      observer.disconnect()
      container.removeEventListener("akariumulti-webview-ready", onReady)
      window.removeEventListener("scroll", syncBounds)
      settleTimers.forEach((timer) => window.clearTimeout(timer))
    }
  }, [navigatorOpen, fullView])
  // Buka dari jalur API/worker menempatkan WebView pada bounds rumus
  // terlebih dulu. Bila layar Flow akun ini SUDAH tampil (akun dan
  // view tidak berubah), tidak ada mount ulang yang memasang bounds
  // layout — jadi selaraskan langsung dari event-nya di sini.
  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    void listen<string>("akariu-open-account", (event) => {
      if (event.payload !== account.id) return
      const scroller = containerRef.current?.closest(".content")
      if (scroller && scroller.scrollTop !== 0) scroller.scrollTop = 0
      const rect = containerRef.current?.getBoundingClientRect()
      if (!rect) return
      void invoke("resize_google_flow", { accountId: account.id, x: rect.left, y: rect.top, width: rect.width, height: rect.height })
    })
      .then((fn) => {
        if (cancelled) fn()
        else unlisten = fn
      })
      .catch(() => {})
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [account.id])
  // Pengawas posisi: sebagian perubahan keadaan tidak memancarkan
  // event apa pun yang didengar mekanisme sinkronisasi di atas
  // (pemulihan scroll oleh browser, perubahan DPI/monitor, dsb.),
  // sehingga bounds WebView bisa tertinggal dan menimpa flow-bar
  // tanpa ada pemicu perbaikan. Periksa rect host secara berkala
  // selama layar Flow tampil: koreksi setiap pergeseran, dan paksa
  // kirim ulang tiap ±6 detik untuk berjaga bila sebuah resize
  // pernah terlewat di sisi Rust.
  useEffect(() => {
    let lastKey = ""
    let ticks = 0
    const timer = window.setInterval(() => {
      // Paksa wadah scroll (.content) kembali ke atas: sisa scroll
      // dari layar lain tidak boleh menggeser posisi WebView.
      const scroller = containerRef.current?.closest(".content")
      if (scroller && scroller.scrollTop !== 0) scroller.scrollTop = 0
      const rect = containerRef.current?.getBoundingClientRect()
      if (!rect) return
      ticks += 1
      const key = `${rect.left}|${rect.top}|${rect.width}|${rect.height}`
      if (key === lastKey && ticks % 8 !== 0) return
      lastKey = key
      void invoke("resize_google_flow", { accountId: account.id, x: rect.left, y: rect.top, width: rect.width, height: rect.height })
    }, 750)
    return () => window.clearInterval(timer)
  }, [account.id])
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && fullView) onToggleFullView()
    }
    window.addEventListener("keydown", onKeyDown)
    return () => window.removeEventListener("keydown", onKeyDown)
  }, [fullView, onToggleFullView])
  return (
    <div className={`flow-shell ${navigatorOpen ? "navigator-open" : ""}`}>
      <div className="flow-bar">
        <button className="back" onClick={onBack}>‹ Accounts</button>
        <span>{status}</span>
        <div className="flow-controls">

           {/* --- TOMBOL TOOL GENERATE MASAL (HANYA UNTUK GOOGLE FLOW) --- */}
          {isFlowAccount && (
            <>
              {!toolOpen && (
                <span style={{ fontSize: "11px", color: "var(--warn)", marginRight: "8px", maxWidth: "150px", lineHeight: 1.2 }}>
                  ⚠ Buat project dulu, baru buka tool ini
                </span>
              )}
              <button
                onClick={() => {
                  const target = toolOpen ? (account.url || "https://flow.google") : FLOW_TOOL_URL
                  setStatus(toolOpen ? "Kembali ke Flow..." : "Membuka Tool...")
                  invoke("navigate_google_flow", { accountId: account.id, url: target })
                    .then(() => {
                      setToolOpen(!toolOpen)
                      setTimeout(() => setStatus("Ready"), 1500)
                    })
                    .catch((error) => {
                      console.error(error)
                      setStatus("Gagal membuka tool.")
                    })
                }}
                style={{ background: "#2563eb", border: "none", color: "#fff", borderRadius: "6px", padding: "0 12px", marginRight: "10px", cursor: "pointer", display: "flex", alignItems: "center", gap: "6px", fontWeight: 600 }}
                title="Pastikan sudah punya project di Google Flow sebelum membuka tool ini"
              >
                {toolOpen ? "← Kembali ke Flow" : "⚡ Tool Generate Masal Otomatis"}
              </button>
            </>
          )}
          {/* ----------------------------------------------------------- */}

           {/* --- TOMBOL REFRESH BARU --- */}
          <button 
            onClick={() => {
              setStatus("Refreshing...");
              invoke("reload_google_flow", { accountId: account.id })
                .then(() => setTimeout(() => setStatus("Ready"), 1500))
                .catch(console.error);
            }}
            style={{ background: "transparent", border: "1px solid var(--border)", color: "var(--text)", borderRadius: "6px", padding: "0 12px", marginRight: "10px", cursor: "pointer", display: "flex", alignItems: "center", gap: "6px" }}
            title="Refresh Halaman"
          >
            <span style={{ fontSize: "16px" }}>⟳</span> Refresh
          </button>
          {/* ----------------------------- */}
          <div className="mini-navigator">
            <button className="navigator-trigger" onClick={onToggleNavigator} aria-expanded={navigatorOpen}>
              <img src={account.avatarUrl || "/google-flow.png"} alt="" />
              <span>{account.name}</span>
              <span aria-hidden="true">▾</span>
            </button>
            {navigatorOpen && (
              <div className="navigator-menu">
                {accounts.map((candidate) => (
                  <button
                    key={candidate.id}
                    className={candidate.id === account.id ? "selected" : ""}
                    onClick={() => onSelectAccount(candidate)}
                  >
                    <img src={candidate.avatarUrl || "/google-flow.png"} alt="" />
                    <span>{candidate.name}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
          <button className="fullscreen" onClick={onToggleFullView}>
            {fullView ? "Exit Full View" : "Full View"}
          </button>
        </div>
      </div>
      <div ref={containerRef} className="webview-host" aria-label="Google Flow WebView" />
    </div>
  )
}
