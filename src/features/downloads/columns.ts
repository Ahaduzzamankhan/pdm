import type { SortKey } from "../../services/types";

export type ColumnId =
  | "fileName"
  | "size"
  | "progress"
  | "status"
  | "speed"
  | "eta"
  | "dateAdded"
  | "connections";

export interface ColumnDef {
  id: ColumnId;
  label: string;
  width: number;
  min: number;
  align: "left" | "right";
  sortKey?: SortKey;
}

// Order here is the default order shown to the user. The widths keep the
// six primary columns inside the default 1180px window with details open.
export const COLUMNS: ColumnDef[] = [
  { id: "fileName", label: "File", width: 240, min: 160, align: "left", sortKey: "fileName" },
  { id: "size", label: "Size", width: 70, min: 58, align: "right", sortKey: "size" },
  { id: "progress", label: "Progress", width: 116, min: 96, align: "left", sortKey: "progress" },
  { id: "status", label: "Status", width: 86, min: 74, align: "left", sortKey: "status" },
  { id: "speed", label: "Speed", width: 76, min: 60, align: "right", sortKey: "speed" },
  { id: "eta", label: "Time left", width: 70, min: 60, align: "right", sortKey: "eta" },
  { id: "dateAdded", label: "Added", width: 110, min: 92, align: "left", sortKey: "dateAdded" },
  { id: "connections", label: "Conn.", width: 56, min: 48, align: "right" },
];

// Secondary columns start hidden so the default window is not crowded. They
// stay one click away in the Columns menu.
export const DEFAULT_HIDDEN: ColumnId[] = ["dateAdded", "connections"];

export const DEFAULT_WIDTHS: Record<ColumnId, number> = COLUMNS.reduce(
  (widths, column) => ({ ...widths, [column.id]: column.width }),
  {} as Record<ColumnId, number>,
);

const STORAGE_KEY = "pdm.table.v1";

export interface TableLayout {
  widths: Record<string, number>;
  hidden: ColumnId[];
}

export function loadLayout(): TableLayout {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { widths: { ...DEFAULT_WIDTHS }, hidden: [...DEFAULT_HIDDEN] };
    const parsed = JSON.parse(raw) as Partial<TableLayout>;
    const widths = { ...DEFAULT_WIDTHS };
    if (parsed.widths && typeof parsed.widths === "object") {
      for (const column of COLUMNS) {
        const value = parsed.widths[column.id];
        if (typeof value === "number" && Number.isFinite(value)) {
          widths[column.id] = Math.max(column.min, Math.round(value));
        }
      }
    }
    const hidden = Array.isArray(parsed.hidden)
      ? parsed.hidden.filter((id): id is ColumnId => COLUMNS.some((column) => column.id === id))
      : [];
    return { widths, hidden };
  } catch {
    return { widths: { ...DEFAULT_WIDTHS }, hidden: [...DEFAULT_HIDDEN] };
  }
}

export function saveLayout(layout: TableLayout): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(layout));
  } catch {
    // A full or blocked storage area is not a reason to break the table.
  }
}
