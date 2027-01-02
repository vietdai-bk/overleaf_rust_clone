import * as Y from 'yjs';
import * as encoding from 'lib0/encoding';
import * as decoding from 'lib0/decoding';
import * as syncProtocol from 'y-protocols/sync';
import * as awarenessProtocol from 'y-protocols/awareness';

const MSG_SYNC = 0;
const MSG_AWARENESS = 1;

export type CollabStatus = 'connecting' | 'connected' | 'disconnected';

export interface PeerPresence {
  clientId: number;
  name: string;
  color: string;
  cursorOffset?: number;
}

export class WebSocketYjsProvider {
  public readonly doc: Y.Doc;
  public readonly awareness: awarenessProtocol.Awareness;
  public readonly ytext: Y.Text;

  private ws: WebSocket | null = null;
  private url: string;
  private destroyed = false;
  private synced = false;
  private reconnectTimer: number | null = null;
  private reconnectDelay = 600;
  private onStatus?: (status: CollabStatus) => void;
  private onSynced?: (synced: boolean) => void;
  private onPeers?: (peers: PeerPresence[]) => void;

  constructor(
    url: string,
    user: { name: string; color: string },
    callbacks?: {
      onStatus?: (status: CollabStatus) => void;
      onSynced?: (synced: boolean) => void;
      onPeers?: (peers: PeerPresence[]) => void;
    },
  ) {
    this.url = url;
    this.onStatus = callbacks?.onStatus;
    this.onSynced = callbacks?.onSynced;
    this.onPeers = callbacks?.onPeers;

    this.doc = new Y.Doc();
    this.ytext = this.doc.getText('codemirror');
    this.awareness = new awarenessProtocol.Awareness(this.doc);
    this.awareness.setLocalStateField('user', {
      name: user.name,
      color: user.color,
      colorLight: `${user.color}33`,
    });

    this.doc.on('update', this.handleDocUpdate);
    this.awareness.on('update', this.handleAwarenessUpdate);
    this.awareness.on('change', this.emitPeers);
    this.connect();
  }

  private emitPeers = () => {
    if (!this.onPeers) return;
    const peers: PeerPresence[] = [];
    this.awareness.getStates().forEach((state, clientId) => {
      if (clientId === this.doc.clientID) return;
      const typed = state as {
        user?: { name?: string; color?: string };
        cursor?: { head?: unknown };
      };
      const u = typed.user;
      if (!u?.name) return;
      let cursorOffset: number | undefined;
      if (typed.cursor?.head) {
        try {
          const abs = Y.createAbsolutePositionFromRelativePosition(
            typed.cursor.head as Y.RelativePosition,
            this.doc,
          );
          if (abs && abs.type === this.ytext) {
            cursorOffset = abs.index;
          }
        } catch {
          // ignore malformed remote cursor payloads
        }
      }
      peers.push({
        clientId,
        name: u.name,
        color: u.color ?? '#1F6E58',
        cursorOffset,
      });
    });
    this.onPeers(peers);
  };

  private connect() {
    if (this.destroyed) return;
    this.onStatus?.('connecting');
    const ws = new WebSocket(this.url);
    ws.binaryType = 'arraybuffer';
    this.ws = ws;

    ws.onopen = () => {
      if (this.destroyed) {
        ws.close();
        return;
      }
      this.reconnectDelay = 600;
      this.onStatus?.('connected');

      // Send SyncStep1
      const syncEnc = encoding.createEncoder();
      encoding.writeVarUint(syncEnc, MSG_SYNC);
      syncProtocol.writeSyncStep1(syncEnc, this.doc);
      ws.send(encoding.toUint8Array(syncEnc));

      // Send local awareness state
      const awEnc = encoding.createEncoder();
      encoding.writeVarUint(awEnc, MSG_AWARENESS);
      encoding.writeVarUint8Array(
        awEnc,
        awarenessProtocol.encodeAwarenessUpdate(this.awareness, [this.doc.clientID]),
      );
      ws.send(encoding.toUint8Array(awEnc));
    };

    ws.onmessage = (event) => {
      if (this.destroyed || !(event.data instanceof ArrayBuffer)) return;
      const data = new Uint8Array(event.data);
      const decoder = decoding.createDecoder(data);
      const messageType = decoding.readVarUint(decoder);

      if (messageType === MSG_SYNC) {
        const encoder = encoding.createEncoder();
        encoding.writeVarUint(encoder, MSG_SYNC);
        const syncMsgType = syncProtocol.readSyncMessage(
          decoder,
          encoder,
          this.doc,
          'ws-remote',
        );
        if (encoding.length(encoder) > 1 && ws.readyState === WebSocket.OPEN) {
          ws.send(encoding.toUint8Array(encoder));
        }
        if (syncMsgType === syncProtocol.messageYjsSyncStep2 && !this.synced) {
          this.synced = true;
          this.onSynced?.(true);
        }
      } else if (messageType === MSG_AWARENESS) {
        awarenessProtocol.applyAwarenessUpdate(
          this.awareness,
          decoding.readVarUint8Array(decoder),
          'ws-remote',
        );
      }
    };

    ws.onclose = () => {
      if (this.destroyed) return;
      this.onStatus?.('disconnected');
      this.synced = false;
      this.onSynced?.(false);
      this.reconnectTimer = window.setTimeout(() => {
        this.reconnectDelay = Math.min(this.reconnectDelay * 1.6, 8000);
        this.connect();
      }, this.reconnectDelay);
    };

    ws.onerror = () => {
      // onclose handles reconnect
    };
  }

  private handleDocUpdate = (update: Uint8Array, origin: unknown) => {
    if (origin === 'ws-remote' || !this.ws || this.ws.readyState !== WebSocket.OPEN) {
      return;
    }
    const encoder = encoding.createEncoder();
    encoding.writeVarUint(encoder, MSG_SYNC);
    syncProtocol.writeUpdate(encoder, update);
    this.ws.send(encoding.toUint8Array(encoder));
  };

  private handleAwarenessUpdate = (
    { added, updated, removed }: { added: number[]; updated: number[]; removed: number[] },
    origin: unknown,
  ) => {
    if (origin === 'ws-remote' || !this.ws || this.ws.readyState !== WebSocket.OPEN) {
      return;
    }
    const changed = added.concat(updated).concat(removed);
    const encoder = encoding.createEncoder();
    encoding.writeVarUint(encoder, MSG_AWARENESS);
    encoding.writeVarUint8Array(
      encoder,
      awarenessProtocol.encodeAwarenessUpdate(this.awareness, changed),
    );
    this.ws.send(encoding.toUint8Array(encoder));
  };

  public destroy() {
    this.destroyed = true;
    if (this.reconnectTimer) {
      window.clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.doc.off('update', this.handleDocUpdate);
    this.awareness.off('update', this.handleAwarenessUpdate);
    this.awareness.off('change', this.emitPeers);
    awarenessProtocol.removeAwarenessStates(this.awareness, [this.doc.clientID], 'local');
    if (this.ws) {
      this.ws.close();
      this.ws = null;
    }
    this.awareness.destroy();
    this.doc.destroy();
  }
}
