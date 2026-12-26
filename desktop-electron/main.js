'use strict';

const { app, BrowserWindow, dialog, shell } = require('electron');
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const http = require('node:http');
const net = require('node:net');
const path = require('node:path');

if (process.env.APPIMAGE) {
  app.commandLine.appendSwitch('no-sandbox');
}

let serverProcess = null;
let mainWindow = null;
let isQuitting = false;
let serverStderrTail = '';

function resolveBinDir() {
  if (app.isPackaged) {
    return path.join(process.resourcesPath, 'bin');
  }
  return path.join(__dirname, 'bin');
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.unref();
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      const port = addr && typeof addr === 'object' ? addr.port : 0;
      server.close((err) => {
        if (err) reject(err);
        else resolve(port);
      });
    });
  });
}

function checkHealth(url) {
  return new Promise((resolve) => {
    const req = http.get(url, { timeout: 1000 }, (res) => {
      res.resume();
      resolve(res.statusCode === 200);
    });
    req.on('error', () => resolve(false));
    req.on('timeout', () => {
      req.destroy();
      resolve(false);
    });
  });
}

async function waitForServer(port, timeoutMs = 15000) {
  const healthUrl = `http://127.0.0.1:${port}/api/health`;
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (serverProcess && serverProcess.exitCode !== null) {
      throw new Error(
        `Backend exited early with code ${serverProcess.exitCode}.\n${serverStderrTail}`,
      );
    }
    if (await checkHealth(healthUrl)) {
      return;
    }
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`Timed out waiting for FerroTeX backend on port ${port}.\n${serverStderrTail}`);
}

function startBackend(port) {
  const binDir = resolveBinDir();
  const exeExt = process.platform === 'win32' ? '.exe' : '';
  const serverBin = path.join(binDir, `ferrotex-server${exeExt}`);
  const tectonicBin = path.join(binDir, `tectonic${exeExt}`);
  const dataDir = path.join(app.getPath('userData'), 'data');

  if (!fs.existsSync(serverBin)) {
    throw new Error(`Embedded backend binary not found at: ${serverBin}`);
  }

  fs.mkdirSync(dataDir, { recursive: true });

  const env = {
    ...process.env,
    FERROTEX_HOST: '127.0.0.1',
    FERROTEX_PORT: String(port),
    FERROTEX_DATA_DIR: dataDir,
    FERROTEX_STATIC_DIR: '',
    FERROTEX_AUTH_REQUIRED: 'false',
    RUST_LOG: process.env.RUST_LOG || 'ferrotex_server=info,ferrotex_core=info',
  };

  if (fs.existsSync(tectonicBin)) {
    env.FERROTEX_TECTONIC_BIN = tectonicBin;
  }

  serverStderrTail = '';
  const child = spawn(serverBin, [], {
    cwd: dataDir,
    env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  const appendLog = (chunk) => {
    const text = chunk.toString('utf8');
    serverStderrTail = (serverStderrTail + text).slice(-4000);
  };

  child.stdout.on('data', appendLog);
  child.stderr.on('data', appendLog);
  child.on('exit', (code, signal) => {
    serverProcess = null;
    if (!isQuitting && code !== 0 && signal !== 'SIGTERM') {
      dialog.showErrorBox(
        'FerroTeX Backend Stopped',
        `The local backend exited unexpectedly (code=${code}, signal=${signal}).\n\n${serverStderrTail}`,
      );
    }
  });

  serverProcess = child;
}

function stopBackend() {
  if (!serverProcess) return;
  const proc = serverProcess;
  serverProcess = null;
  try {
    proc.kill('SIGTERM');
  } catch {
    return;
  }
  setTimeout(() => {
    try {
      if (proc.exitCode === null) {
        proc.kill('SIGKILL');
      }
    } catch {
      // already exited
    }
  }, 2000).unref();
}

function createWindow(targetUrl) {
  let baseOrigin = null;
  try {
    baseOrigin = new URL(targetUrl).origin;
  } catch {
    baseOrigin = null;
  }

  const win = new BrowserWindow({
    width: 1440,
    height: 900,
    minWidth: 1024,
    minHeight: 640,
    title: 'FerroTeX',
    icon: path.join(__dirname, 'icon.png'),
    autoHideMenuBar: true,
    show: false,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
    },
  });

  win.once('ready-to-show', () => {
    win.show();
  });

  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/i.test(url) && (!baseOrigin || !url.startsWith(baseOrigin))) {
      void shell.openExternal(url);
      return { action: 'deny' };
    }
    return { action: 'allow' };
  });

  win.webContents.on('will-navigate', (event, url) => {
    if (/^https?:/i.test(url) && baseOrigin && !url.startsWith(baseOrigin)) {
      event.preventDefault();
      void shell.openExternal(url);
    }
  });

  win.on('closed', () => {
    mainWindow = null;
  });

  void win.loadURL(targetUrl);
  mainWindow = win;
}

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    if (mainWindow) {
      if (mainWindow.isMinimized()) mainWindow.restore();
      mainWindow.focus();
    }
  });

  app.whenReady().then(async () => {
    try {
      const remoteUrl = (process.env.FERROTEX_REMOTE_URL || '').trim();
      if (remoteUrl) {
        createWindow(remoteUrl);
        return;
      }

      const port = await getFreePort();
      startBackend(port);
      await waitForServer(port, 15000);
      createWindow(`http://127.0.0.1:${port}/`);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      dialog.showErrorBox('Failed to start FerroTeX', message);
      stopBackend();
      app.quit();
    }
  });

  app.on('before-quit', () => {
    isQuitting = true;
    stopBackend();
  });

  app.on('window-all-closed', () => {
    isQuitting = true;
    stopBackend();
    if (process.platform !== 'darwin') {
      app.quit();
    }
  });
}
