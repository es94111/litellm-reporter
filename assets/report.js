(() => {
  "use strict";

  const tabs = Array.from(document.querySelectorAll("[role='tab']"));
  const panels = Array.from(document.querySelectorAll("[role='tabpanel']"));
  const filter = document.querySelector("[data-table-filter]");
  const filterStatus = document.querySelector("[data-filter-status]");

  function updateFilterStatus(panel) {
    if (!filterStatus || !panel) return;
    const rows = Array.from(panel.querySelectorAll("tbody tr[data-search]"));
    const visibleRows = rows.filter((row) => !row.hidden);
    filterStatus.textContent = `顯示 ${visibleRows.length} / ${rows.length} 筆`;
  }

  function activateTab(tab) {
    const target = tab.getAttribute("aria-controls");
    tabs.forEach((item) => {
      const selected = item === tab;
      item.setAttribute("aria-selected", String(selected));
      item.tabIndex = selected ? 0 : -1;
    });
    panels.forEach((panel) => {
      panel.hidden = panel.id !== target;
    });
    if (filter) {
      filter.value = "";
      filter.placeholder = tab.dataset.filterPlaceholder ?? "篩選目前資料表";
      filterRows("");
    }
  }

  function activePanel() {
    return panels.find((panel) => !panel.hidden);
  }

  function filterRows(query) {
    const panel = activePanel();
    if (!panel) return;
    const normalized = query.trim().toLocaleLowerCase();
    panel.querySelectorAll("tbody tr[data-search]").forEach((row) => {
      row.hidden = normalized !== "" && !row.dataset.search.includes(normalized);
    });
    updateFilterStatus(panel);
  }

  function legacyCopy(value) {
    const textarea = document.createElement("textarea");
    textarea.value = value;
    textarea.setAttribute("readonly", "");
    textarea.style.position = "fixed";
    textarea.style.opacity = "0";
    document.body.appendChild(textarea);
    textarea.select();
    try {
      return document.execCommand("copy");
    } catch {
      return false;
    } finally {
      textarea.remove();
    }
  }

  async function copyRequestId(cell) {
    const value = cell.dataset.copyRequestId;
    if (!value) return;

    let copied = false;
    if (navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(value);
        copied = true;
      } catch {
        copied = false;
      }
    }
    if (!copied) {
      copied = legacyCopy(value);
    }
    if (!copied) return;

    const originalTitle = cell.title;
    cell.dataset.copyStatus = "copied";
    cell.title = "已複製完整 Request ID";
    window.setTimeout(() => {
      delete cell.dataset.copyStatus;
      cell.title = originalTitle;
    }, 1500);
  }

  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => activateTab(tab));
    tab.addEventListener("keydown", (event) => {
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      let next = index;
      if (event.key === "Home") {
        next = 0;
      } else if (event.key === "End") {
        next = tabs.length - 1;
      } else {
        const direction = event.key === "ArrowRight" ? 1 : -1;
        next = (index + direction + tabs.length) % tabs.length;
      }
      tabs[next].focus();
      activateTab(tabs[next]);
    });
  });

  if (filter) {
    filter.addEventListener("input", () => filterRows(filter.value));
  }

  document.querySelectorAll("[data-copy-request-id]").forEach((cell) => {
    cell.addEventListener("dblclick", (event) => {
      event.preventDefault();
      void copyRequestId(cell);
    });
  });

  document.querySelectorAll(".sort-button").forEach((button) => {
    button.addEventListener("click", () => {
      const table = button.closest("table");
      const body = table && table.tBodies[0];
      if (!body) return;
      const column = Number(button.dataset.column);
      const numeric = button.dataset.numeric === "true";
      const ascending = button.dataset.direction !== "asc";
      const rows = Array.from(body.querySelectorAll("tr[data-search]"));
      rows.sort((left, right) => {
        const a = left.cells[column]?.dataset.value ?? left.cells[column]?.textContent ?? "";
        const b = right.cells[column]?.dataset.value ?? right.cells[column]?.textContent ?? "";
        const comparison = numeric
          ? Number(a) - Number(b)
          : a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
        return ascending ? comparison : -comparison;
      });
      rows.forEach((row) => body.appendChild(row));
      table.querySelectorAll(".sort-button").forEach((item) => {
        item.removeAttribute("data-direction");
      });
      button.dataset.direction = ascending ? "asc" : "desc";
    });
  });

  updateFilterStatus(activePanel());
})();
