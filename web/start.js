import "./aikyatchi.js";
import init from "./tickets.js";
init().catch(error => {
  console.error(error);
  document.body.textContent = "10Tickets: failed to load. Refresh this page. Не удалось запустить приложение. Обновите страницу.";
});
