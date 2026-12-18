import { useMemo, useState } from "react";
import { api } from "./api";
import { CoverInfoForm } from "./CoverInfoForm";
import { DataGrid, type ColumnDef } from "./DataGrid";
import { DEFAULT_COVER_INFO, type BlueprintGrid, type CoverInfo, type McqColumnIndices } from "./types";

interface McqRow {
  values: string[];
  selectEasy: number;
  selectMedium: number;
  selectHard: number;
  bankEasy: number;
  bankMedium: number;
  bankHard: number;
  status: string;
}

const MIN_FONT = 8;
const MAX_FONT = 28;
const STATUS_OK = "Đạt yêu cầu";

function toInt(s: string | number | undefined): number {
  if (s === undefined) return 0;
  const n = typeof s === "number" ? s : parseInt(s, 10);
  return Number.isFinite(n) ? n : 0;
}

export function McqTab() {
  const [folder, setFolder] = useState("");
  const [grid, setGrid] = useState<BlueprintGrid | null>(null);
  const [cols, setCols] = useState<McqColumnIndices | null>(null);
  const [rows, setRows] = useState<McqRow[]>([]);
  const [fontSize, setFontSize] = useState(13);
  const [status, setStatus] = useState<{ message: string; isError: boolean }>({ message: "", isError: false });
  const [cover, setCover] = useState<CoverInfo>(DEFAULT_COVER_INFO);

  const setOk = (message: string) => setStatus({ message, isError: false });
  const setErr = (message: string) => setStatus({ message, isError: true });

  const recomputeStatusFor = (row: McqRow, c: McqColumnIndices): string => {
    const reqEasy = c.easy !== null ? toInt(row.values[c.easy]) : 0;
    const reqMedium = c.medium !== null ? toInt(row.values[c.medium]) : 0;
    const reqHard = c.hard !== null ? toInt(row.values[c.hard]) : 0;
    const ok = row.bankEasy >= reqEasy && row.bankMedium >= reqMedium && row.bankHard >= reqHard;
    return ok ? STATUS_OK : "";
  };

  const handleChooseFolder = async () => {
    const picked = await api.pickFolder();
    if (!picked) return;

    setFolder(picked);
    setOk("");
    setGrid(null);
    setCols(null);
    setRows([]);

    const blueprintPath = await api.findBlueprintFile(picked);
    if (!blueprintPath) {
      setErr("Không tìm thấy file Blueprint.docx trong thư mục đã chọn.");
      return;
    }

    try {
      const bp = await api.readBlueprint(picked);
      const columnIndices = await api.resolveMcqColumns(bp.headers);

      const missing: string[] = [];
      if (columnIndices.easy === null) missing.push("Dễ");
      if (columnIndices.medium === null) missing.push("TB");
      if (columnIndices.hard === null) missing.push("Khó");
      if (missing.length > 0) {
        setErr(`Không tìm thấy cột nguồn: ${missing.join(", ")}. Cột chọn tương ứng sẽ bị khóa ở giá trị 0.`);
      }

      const bankCounts = await api.computeBankCounts(picked);

      const newRows: McqRow[] = await Promise.all(
        bp.rows.map(async (values) => {
          const uid = columnIndices.uid !== null ? values[columnIndices.uid] ?? "" : "";
          const key = await api.normalizeUid(uid);
          const bank = bankCounts[key] ?? { easy: 0, medium: 0, hard: 0 };
          const row: McqRow = {
            values,
            selectEasy: 0,
            selectMedium: 0,
            selectHard: 0,
            bankEasy: bank.easy,
            bankMedium: bank.medium,
            bankHard: bank.hard,
            status: "",
          };
          row.status = recomputeStatusFor(row, columnIndices);
          return row;
        })
      );

      setGrid(bp);
      setCols(columnIndices);
      setRows(newRows);
    } catch (e) {
      setErr(`Lỗi khi đọc file Blueprint: ${e}`);
    }
  };

  const updateSelect = (rowIndex: number, field: "selectEasy" | "selectMedium" | "selectHard", raw: string) => {
    if (!cols) return;
    setRows((prev) => {
      const next = [...prev];
      const row = { ...next[rowIndex] };
      const sourceIdx = field === "selectEasy" ? cols.easy : field === "selectMedium" ? cols.medium : cols.hard;
      const max = sourceIdx !== null ? toInt(row.values[sourceIdx]) : 0;
      let value = toInt(raw);
      if (value < 0) value = 0;
      if (value > max) value = max;
      row[field] = value;
      next[rowIndex] = row;
      return next;
    });
  };

  const totals = useMemo(() => {
    const easy = rows.reduce((s, r) => s + r.selectEasy, 0);
    const medium = rows.reduce((s, r) => s + r.selectMedium, 0);
    const hard = rows.reduce((s, r) => s + r.selectHard, 0);
    return { easy, medium, hard, all: easy + medium + hard };
  }, [rows]);

  const handleReset = () => {
    setRows((prev) => prev.map((r) => ({ ...r, selectEasy: 0, selectMedium: 0, selectHard: 0 })));
    setOk("Đã reset toàn bộ số câu đã chọn về 0.");
  };

  const handleExportStructureCsv = async () => {
    if (!grid || !cols) {
      setErr("Chưa có dữ liệu Blueprint để xuất.");
      return;
    }
    const path = await api.pickSaveFile("CauTrucDeThi.csv", "csv");
    if (!path) return;
    try {
      const data = rows.map((r) => ({
        uid: cols.uid !== null ? r.values[cols.uid] ?? "" : "",
        easy: r.selectEasy,
        medium: r.selectMedium,
        hard: r.selectHard,
      }));
      await api.exportExamStructureCsv(path, data, cover);
      setOk(`Đã xuất file cấu trúc đề thi: ${path}`);
    } catch (e) {
      setErr(`Lỗi khi xuất file cấu trúc đề thi: ${e}`);
    }
  };

  const handleImportStructureCsv = async () => {
    if (!grid || !cols) {
      setErr("Chưa có dữ liệu Blueprint để nhập.");
      return;
    }
    const path = await api.pickOpenFile("csv");
    if (!path) return;
    try {
      const imported = await api.importExamStructureCsv(path);
      const byUid = new Map(imported.rows.map((r) => [r.uid, r]));
      let matched = 0;
      setRows((prev) =>
        prev.map((row) => {
          const uid = cols.uid !== null ? row.values[cols.uid] ?? "" : "";
          const found = byUid.get(uid);
          if (!found) return row;
          matched++;
          const updated = { ...row, selectEasy: found.easy, selectMedium: found.medium, selectHard: found.hard };
          return updated;
        })
      );
      setCover(imported.cover);
      setOk(`Đã nhập ${matched}/${rows.length} dòng từ file cấu trúc đề thi.`);
    } catch (e) {
      setErr(`Lỗi khi nhập file cấu trúc đề thi: ${e}`);
    }
  };

  const handleExportWord = async () => {
    if (!grid || !cols) {
      setErr("Chưa có dữ liệu Blueprint để xuất đề thi.");
      return;
    }
    const requests = rows
      .map((r) => ({
        uid: cols.uid !== null ? r.values[cols.uid] ?? "" : "",
        easy: r.selectEasy,
        medium: r.selectMedium,
        hard: r.selectHard,
      }))
      .filter((r) => r.easy > 0 || r.medium > 0 || r.hard > 0);

    if (requests.length === 0) {
      setErr("Chưa chọn số câu nào (Dễ/TB/Khó) để xuất đề thi.");
      return;
    }

    const path = await api.pickSaveFile("DeThi.docx", "docx");
    if (!path) return;

    try {
      const summary = await api.exportExamWord(folder, requests, path, cover);
      let message = `Đã xuất đề thi với ${summary.count} câu vào: ${path}`;
      if (summary.warnings.length > 0) {
        message += "\nCảnh báo:\n" + summary.warnings.join("\n");
      }
      setStatus({ message, isError: summary.warnings.length > 0 });
    } catch (e) {
      setErr(`Lỗi khi xuất đề thi: ${e}`);
    }
  };

  const adjustFont = (delta: number) => setFontSize((f) => Math.min(MAX_FONT, Math.max(MIN_FONT, f + delta)));

  const columns: ColumnDef[] = useMemo(() => {
    if (!grid || !cols) return [];
    const highlightSet = new Set([cols.easy, cols.medium, cols.hard].filter((i): i is number => i !== null));
    const redSet = new Set([cols.questions_in_exam, cols.questions_to_compose].filter((i): i is number => i !== null));

    const baseColumns: ColumnDef[] = grid.headers.map((header, idx) => ({
      key: `h${idx}`,
      header,
      width: redSet.has(idx) ? 55 : undefined,
      colorClass: highlightSet.has(idx) ? "yellow" : redSet.has(idx) ? "red" : undefined,
      render: (rowIndex) => rows[rowIndex]?.values[idx] ?? "",
    }));

    const selectColumns: ColumnDef[] = [
      {
        key: "selectEasy",
        header: "Chọn số câu Dễ",
        render: (rowIndex) => (
          <input
            type="number"
            value={rows[rowIndex]?.selectEasy ?? 0}
            onChange={(e) => updateSelect(rowIndex, "selectEasy", e.target.value)}
          />
        ),
      },
      {
        key: "selectMedium",
        header: "Chọn số câu TB",
        render: (rowIndex) => (
          <input
            type="number"
            value={rows[rowIndex]?.selectMedium ?? 0}
            onChange={(e) => updateSelect(rowIndex, "selectMedium", e.target.value)}
          />
        ),
      },
      {
        key: "selectHard",
        header: "Chọn số câu Khó",
        render: (rowIndex) => (
          <input
            type="number"
            value={rows[rowIndex]?.selectHard ?? 0}
            onChange={(e) => updateSelect(rowIndex, "selectHard", e.target.value)}
          />
        ),
      },
    ];

    const bankColumns: ColumnDef[] = [
      {
        key: "bankEasy",
        header: "Số câu có trong ngân hàng Dễ",
        width: 55,
        colorClass: "orange",
        render: (rowIndex) => rows[rowIndex]?.bankEasy ?? 0,
      },
      {
        key: "bankMedium",
        header: "Số câu có trong ngân hàng TB",
        width: 55,
        colorClass: "orange",
        render: (rowIndex) => rows[rowIndex]?.bankMedium ?? 0,
      },
      {
        key: "bankHard",
        header: "Số câu có trong ngân hàng Khó",
        width: 55,
        colorClass: "orange",
        render: (rowIndex) => rows[rowIndex]?.bankHard ?? 0,
      },
    ];

    const statusColumn: ColumnDef = {
      key: "status",
      header: "Tình trạng",
      render: (rowIndex) => rows[rowIndex]?.status ?? "",
    };

    return [...baseColumns, ...selectColumns, ...bankColumns, statusColumn];
  }, [grid, cols, rows]);

  return (
    <div className="tab-content">
      <div className="toolbar">
        <button onClick={handleChooseFolder}>Chọn thư mục đề thi...</button>
        <button onClick={handleExportStructureCsv}>Xuất file cấu trúc đề thi...</button>
        <button onClick={handleImportStructureCsv}>Nhập file cấu trúc đề thi...</button>
        <button onClick={handleExportWord}>Xuất đề thi Word...</button>
        <span className="folder-path">{folder}</span>
      </div>

      <CoverInfoForm
        legend="Thông tin đề thi (đưa vào file Word đề thi)"
        hint={'Thông tin này được lưu/nạp chung với file cấu trúc đề thi (nút "Xuất/Nhập file cấu trúc đề thi..." ở trên).'}
        cover={cover}
        onChange={setCover}
      />

      <div className="toolbar">
        <span>Cỡ chữ lưới:</span>
        <button onClick={() => adjustFont(-1)}>A-</button>
        <span className="font-size-value">{fontSize}</span>
        <button onClick={() => adjustFont(1)}>A+</button>
      </div>

      <p className={status.isError ? "status-error" : "status-ok"}>{status.message}</p>

      <DataGrid columns={columns} rowCount={rows.length} fontSize={fontSize} />

      <div className="bottom-bar">
        <button onClick={handleReset}>Reset lựa chọn</button>
        <div className="totals">
          <strong>Tổng Dễ:</strong> {totals.easy} &nbsp; <strong>Tổng TB:</strong> {totals.medium} &nbsp;
          <strong>Tổng Khó:</strong> {totals.hard} &nbsp; <strong>Tổng cộng:</strong> {totals.all}
        </div>
      </div>
    </div>
  );
}
