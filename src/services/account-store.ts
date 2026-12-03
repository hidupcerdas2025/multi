import { invoke } from "@tauri-apps/api/core"

export type StoredAccount = {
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

const STORAGE_KEY = "akariumulti-accounts"

function isAccount(value: unknown): value is StoredAccount {
  if (!value || typeof value !== "object") return false
  const a = value as Partial<StoredAccount>
  return (
    typeof a.id === "string" &&
    typeof a.name === "string" &&
    (a.email === null || typeof a.email === "string") &&
    (a.avatarUrl === null || typeof a.avatarUrl === "string") &&
    typeof a.avatar === "string" &&
    typeof a.favorite === "boolean" &&
    typeof a.order === "number"
  )
}

export async function loadAccounts(): Promise<StoredAccount[]> {
  try {
    const native = await invoke<unknown>("load_accounts")
    if (native !== null && native !== undefined) {
      if (!Array.isArray(native) || !native.every(isAccount)) {
        console.warn("Format data tidak sesuai, mengembalikan daftar kosong untuk mencegah crash.");
        return [];
      }
      localStorage.removeItem(STORAGE_KEY)
      return [...native].sort((a, b) => a.order - b.order)
    }

    const raw = localStorage.getItem(STORAGE_KEY)
    if (raw !== null) {
      const parsed: unknown = JSON.parse(raw)
      if (!Array.isArray(parsed) || !parsed.every(isAccount)) return [];
      await invoke("save_accounts", { accounts: parsed })
      localStorage.removeItem(STORAGE_KEY)
      return [...parsed].sort((a, b) => a.order - b.order)
    }
    return []
  } catch (error) {
    console.error("AkariuMulti account data could not be loaded", error)
    return []
  }
}

export async function saveAccounts(accounts: StoredAccount[]) {
  try {
    if (!accounts.every(isAccount)) throw new Error("Invalid account data")
    await invoke("save_accounts", { accounts })
    localStorage.removeItem(STORAGE_KEY)
  } catch (error) {
    console.error("AkariuMulti account data could not be saved", error)
  }
}
