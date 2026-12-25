const { contextBridge, ipcRenderer } = require('electron');
contextBridge.exposeInMainWorld('api', {
  call: (name, data) => ipcRenderer.invoke('api', name, data),
  on: (fn) => ipcRenderer.on('event', (_e, m) => fn(m))
});
