import type { CoverInfo } from "./types";

interface Props {
  legend: string;
  hint: string;
  cover: CoverInfo;
  onChange: (cover: CoverInfo) => void;
}

export function CoverInfoForm({ legend, hint, cover, onChange }: Props) {
  const update = (field: keyof CoverInfo, value: string) => onChange({ ...cover, [field]: value });

  return (
    <fieldset className="cover-info-form">
      <legend>{legend}</legend>
      <div className="cover-info-grid">
        <label>
          Môn thi
          <input value={cover.subject} onChange={(e) => update("subject", e.target.value)} />
        </label>
        <label>
          Hệ/Khóa, Mã lớp HP
          <input value={cover.class_info} onChange={(e) => update("class_info", e.target.value)} />
        </label>
        <label>
          Thời gian làm bài (phút)
          <input value={cover.duration_minutes} onChange={(e) => update("duration_minutes", e.target.value)} />
        </label>
        <label>
          Ghi chú tài liệu
          <input value={cover.materials_note} onChange={(e) => update("materials_note", e.target.value)} />
        </label>
        <label>
          Người duyệt đề thi
          <input value={cover.approver} onChange={(e) => update("approver", e.target.value)} />
        </label>
      </div>
      <p className="hint-text">{hint}</p>
    </fieldset>
  );
}
