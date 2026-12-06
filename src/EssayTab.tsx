import { useMemo, useState } from "react";
import { api } from "./api";
import { DataGrid, type ColumnDef } from "./DataGrid";
import { FilePickerDialog } from "./FilePickerDialog";
import { DEFAULT_COVER_INFO, type BlueprintGrid, type CoverInfo, type EssayColumnIndices } from "./types";

interface EssayRow {
  values: string[];
  selectedFiles: string[];
}

const MIN_FONT = 8;
const MAX_FONT = 28;

function toInt(s: string | undefined): number {
  if (s === undefined) return 0;
  const n = parseInt(s, 10);
  return Number.isFinite(n) ? n : 0;
}

export function EssayTab() {
  const [folder, setFolder] = useState("");
  const [grid, setGrid] = useState<BlueprintGrid | null>(null);
  const [cols, setCols] = useState<EssayColumnIndices | null>(null);
  const [rows, setRows] = useState<EssayRow[]>([]);
  const [availableFiles, setAvailableFiles] = useState<string[]>([]);
  const [fontSize, setFontSize] = useState(13);
  const [status, setStatus] = useState<{ message: string; isError: boolean }>({ message: "", isError: false });
  const [pickerRow, setPickerRow] = useState<number | null>(null);
  const [cover, setCover] = useState<CoverInfo>(DEFAULT_COVER_INFO);

  const updateCover = (field: keyof CoverInfo, value: string) => setCover((prev) => ({ ...prev, [field]: value }));

  const setOk = (message: string) => setStatus({ message, isError: false });
  const setErr = (message: string) => setStatus({ message, isError: true });

  const handleChooseFolder = async () => {
    const picked = await api.pickFolder();
    if (!picked) return;

    setFolder(picked);
    setOk("");
    setGrid(null);
    setCols(null);
    setRows([]);
    await api.essayResetDraw();

    const blueprintPath = await api.findBlueprintFile(picked);
    if (!blueprintPath) {
      setErr("Không tìm thấy file Blueprint.docx trong thư mục đã chọn.");
      return;
    }

    try {
      const bp = await api.readBlueprint(picked);
      const columnIndices = await api.resolveEssayColumns(bp.headers);
      if (columnIndices.expected_count === null) {
        setErr("Không tìm thấy cột 'Số câu dự kiến trong đề' trong Blueprint.");
        return;
      }

      const files = await api.listDetailFileNames(picked);
      setAvailableFiles(files);

      const newRows: EssayRow[] = bp.rows.map((values) => ({ values, selectedFiles: [] }));

      setGrid(bp);
      setCols(columnIndices);
      setRows(newRows);

      const hasQualifying = bp.rows.some((r) => toInt(r[columnIndices.expected_count!]) >= 1);
      if (!hasQualifying) {
        setErr("Không có dòng nào trong Blueprint có 'Số câu dự kiến trong đề' >= 1.");
      }

      const csvPath = await api.findSingleCsvFile(picked);
      if (csvPath) {
        const imported = await api.importEssayStructureCsv(csvPath);
        const byUid = new Map(imported.rows.map((r) => [r.uid, r]));
        let matched = 0;
        setRows((prev) =>
          prev.map((row) => {
            const uid = columnIndices.uid !== null ? row.values[columnIndices.uid] ?? "" : "";
            const found = byUid.get(uid);
            if (!found) return row;
            matched++;
            return { ...row, selectedFiles: found.file_names };
          })
        );
        setCover(imported.cover);
        setOk(`Đã tự động nạp file ánh xạ: ${csvPath.split(/[\\/]/).pop()} (${matched} dòng khớp).`);
      }
    } catch (e) {
      setErr(`Lỗi khi đọc file Blueprint: ${e}`);
    }
  };

  const handleExportStructureCsv = async () => {
    if (!grid || !cols) {
      setErr("Chưa có dữ liệu để xuất file ánh xạ.");
      return;
    }
    const path = await api.pickSaveFile("AnhXaTuLuan.csv", "csv");
    if (!path) return;
    try {
      const data = rows.map((r) => ({
        uid: cols.uid !== null ? r.values[cols.uid] ?? "" : "",
        file_names: r.selectedFiles,
      }));
      await api.exportEssayStructureCsv(path, data, cover);
      setOk(`Đã xuất file ánh xạ tự luận: ${path}`);
    } catch (e) {
      setErr(`Lỗi khi xuất file ánh xạ tự luận: ${e}`);
    }
  };

  const handleImportStructureCsv = async () => {
    if (!grid || !cols) {
      setErr("Chưa có dữ liệu để nhập file ánh xạ.");
      return;
    }
    const path = await api.pickOpenFile("csv");
    if (!path) return;
    try {
      const imported = await api.importEssayStructureCsv(path);
      const byUid = new Map(imported.rows.map((r) => [r.uid, r]));
      let matched = 0;
      setRows((prev) =>
        prev.map((row) => {
          const uid = cols.uid !== null ? row.values[cols.uid] ?? "" : "";
          const found = byUid.get(uid);
          if (!found) return row;
          matched++;
          return { ...row, selectedFiles: found.file_names };
        })
      );
      setCover(imported.cover);
      setOk(`Đã nhập ánh xạ cho ${matched} dòng từ file: ${path}`);
    } catch (e) {
      setErr(`Lỗi khi nhập file ánh xạ tự luận: ${e}`);
    }
  };

  const handleExportWord = async () => {
    if (!grid || !cols) {
      setErr("Chưa có dữ liệu để xuất đề thi tự luận.");
      return;
    }
    const mappings = rows
      .map((r) => ({
        uid: cols.uid !== null ? r.values[cols.uid] ?? "" : "",
        expected_count: cols.expected_count !== null ? toInt(r.values[cols.expected_count]) : 0,
        file_names: r.selectedFiles,
      }))
      .filter((m) => m.expected_count >= 1);

    const warnings: string[] = [];
    for (const m of mappings) {
      if (m.file_names.length === 0) warnings.push(`UID '${m.uid}': chưa chọn file nào.`);
    }

    const usable = mappings.filter((m) => m.file_names.length > 0);
    if (usable.length === 0) {
      setErr("Chưa ánh xạ file nào cho các dòng cần biên soạn.");
      return;
    }

    const path = await api.pickSaveFile("DeThiTuLuan.docx", "docx");
    if (!path) return;

    try {
      const summary = await api.essayBuildAndExportWord(folder, usable, path);
      const allWarnings = [...warnings, ...summary.warnings];
      let message = `Đã xuất đề thi tự luận với ${summary.count} câu vào: ${path}`;
      if (allWarnings.length > 0) message += "\nCảnh báo:\n" + allWarnings.join("\n");
      setStatus({ message, isError: allWarnings.length > 0 });
    } catch (e) {
      setErr(`Lỗi khi xuất đề thi tự luận: ${e}`);
    }
  };

  const handleExportPaper = async () => {
    const path = await api.pickSaveFile("DeThiTuLuan_ThiGiay.docx", "docx");
    if (!path) return;
    try {
      const summary = await api.essayExportPaper(path, cover);
      let message = `Đã xuất đề thi giấy với ${summary.count} câu vào: ${path}`;
      if (summary.warnings.length > 0) message += "\nCảnh báo:\n" + summary.warnings.join("\n");
      setStatus({ message, isError: summary.warnings.length > 0 });
    } catch (e) {
      setErr(`${e}`);
    }
  };

  const handleReset = async () => {
    await api.essayResetDraw();
    setOk("Đã reset — lần xuất đề thi tự luận (Word) tiếp theo sẽ bốc ngẫu nhiên bộ đề mới.");
  };

  const adjustFont = (delta: number) => setFontSize((f) => Math.min(MAX_FONT, Math.max(MIN_FONT, f + delta)));

  const columns: ColumnDef[] = useMemo(() => {
    if (!grid || !cols) return [];
    const redIdx = cols.expected_count;

    const baseColumns: ColumnDef[] = grid.headers.map((header, idx) => ({
      key: `h${idx}`,
      header,
      width: idx === redIdx ? 55 : undefined,
      colorClass: idx === redIdx ? "red" : undefined,
      render: (rowIndex) => rows[rowIndex]?.values[idx] ?? "",
    }));

    const selectedFilesColumn: ColumnDef = {
      key: "selectedFiles",
      header: "File đã chọn",
      colorClass: "red",
      render: (rowIndex) => rows[rowIndex]?.selectedFiles.join(", ") ?? "",
    };

    const actionColumn: ColumnDef = {
      key: "action",
      header: "Thao tác",
      width: 140,
      render: (rowIndex) => {
        const expected = redIdx !== null ? toInt(rows[rowIndex]?.values[redIdx]) : 0;
        if (expected < 1) return null;
        return <button onClick={() => setPickerRow(rowIndex)}>Chọn file...</button>;
      },
    };

    return [...baseColumns, selectedFilesColumn, actionColumn];
  }, [grid, cols, rows]);

  return (
    <div className="tab-content">
      <div className="toolbar">
        <button onClick={handleChooseFolder}>Chọn thư mục đề thi tự luận...</button>
        <button onClick={handleExportStructureCsv}>Xuất file ánh xạ...</button>
        <button onClick={handleImportStructureCsv}>Nhập file ánh xạ...</button>
        <span className="folder-path">{folder}</span>
      </div>

      <div className="toolbar">
        <span>Cỡ chữ lưới:</span>
        <button onClick={() => adjustFont(-1)}>A-</button>
        <span className="font-size-value">{fontSize}</span>
        <button onClick={() => adjustFont(1)}>A+</button>
      </div>

      <p className={status.isError ? "status-error" : "status-ok"} style={{ whiteSpace: "pre-wrap" }}>
        {status.message}
      </p>

      <DataGrid columns={columns} rowCount={rows.length} fontSize={fontSize} />

      <fieldset className="cover-info-form">
        <legend>Thông tin đề thi (dùng cho bản "thi giấy")</legend>
        <div className="cover-info-grid">
          <label>
            Môn thi
            <input value={cover.subject} onChange={(e) => updateCover("subject", e.target.value)} />
          </label>
          <label>
            Hệ/Khóa, Mã lớp HP
            <input value={cover.class_info} onChange={(e) => updateCover("class_info", e.target.value)} />
          </label>
          <label>
            Thời gian làm bài (phút)
            <input value={cover.duration_minutes} onChange={(e) => updateCover("duration_minutes", e.target.value)} />
          </label>
          <label>
            Ghi chú tài liệu
            <input value={cover.materials_note} onChange={(e) => updateCover("materials_note", e.target.value)} />
          </label>
          <label>
            Người duyệt đề thi
            <input value={cover.approver} onChange={(e) => updateCover("approver", e.target.value)} />
          </label>
        </div>
        <p className="hint-text">
          Thông tin này được lưu/nạp chung với file ánh xạ (nút "Xuất/Nhập file ánh xạ..." ở trên).
        </p>
      </fieldset>

      <div className="bottom-bar">
        <button onClick={handleExportWord}>Xuất đề thi tự luận (Word)...</button>
        <button onClick={handleExportPaper}>Xuất đề thi tự luận Word (thi giấy)...</button>
        <button onClick={handleReset}>Reset (bốc đề mới)</button>
      </div>

      {pickerRow !== null && (
        <FilePickerDialog
          rowLabel={`UID ${cols?.uid !== null && cols ? rows[pickerRow]?.values[cols.uid] : ""}`}
          availableFiles={availableFiles}
          preSelected={rows[pickerRow]?.selectedFiles ?? []}
          onConfirm={(selected) => {
            setRows((prev) => {
              const next = [...prev];
              next[pickerRow] = { ...next[pickerRow], selectedFiles: selected };
              return next;
            });
            setPickerRow(null);
          }}
          onCancel={() => setPickerRow(null)}
        />
      )}
    </div>
  );
}
