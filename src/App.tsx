import { useState } from "react";
import "./App.css";
import { McqTab } from "./McqTab";
import { EssayTab } from "./EssayTab";

function App() {
  const [activeTab, setActiveTab] = useState<"mcq" | "essay">("mcq");

  return (
    <div className="app-root">
      <div className="tab-bar">
        <button className={activeTab === "mcq" ? "tab-button active" : "tab-button"} onClick={() => setActiveTab("mcq")}>
          Trắc nghiệm
        </button>
        <button
          className={activeTab === "essay" ? "tab-button active" : "tab-button"}
          onClick={() => setActiveTab("essay")}
        >
          Tự luận
        </button>
      </div>

      <div className="tab-panel" style={{ display: activeTab === "mcq" ? "block" : "none" }}>
        <McqTab />
      </div>
      <div className="tab-panel" style={{ display: activeTab === "essay" ? "block" : "none" }}>
        <EssayTab />
      </div>
    </div>
  );
}

export default App;
