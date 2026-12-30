import {Logger} from '@nestjs/common';
import {EventEmitter, getEventListeners} from 'events';
import {Agent, request} from 'https';
import {AsyncLocalStorage} from 'async_hooks';
import {FetchClient} from '@/client/http-client';
import {ABORT_CONTROLLER, COMB_KEY} from '@/asyncstore/async-storage-const';
import type {ConfigService} from '@/config/config-service';
import type {SemaphorService} from '@/semaphor/semaphor-service';

jest.mock('https', () => ({...jest.requireActual('https'), request: jest.fn()}));

interface FakeServer {
  sent: {options: any, body: string}[];
  // how the next request is answered: [status, body], 'hang' (never answers) or an Error (connection error)
  reply: [number, string] | 'hang' | Error;
}

// replaces https.request: records what was sent and answers like the remote client would
function fakeServer(): FakeServer {
  const server: FakeServer = {sent: [], reply: [200, '']};
  (request as unknown as jest.Mock).mockImplementation((options: any, onResponse: (res: EventEmitter & {statusCode: number}) => void) => {
    const req = new EventEmitter() as EventEmitter & {write: (b: string) => void, end: () => void};
    const sent = {options, body: ''};
    server.sent.push(sent);
    req.write = (b: string): void => {
      sent.body += b;
    };
    req.end = (): void => {
      const {reply} = server;
      setImmediate(() => {
        if (reply === 'hang') {
          return;
        }
        if (reply instanceof Error) {
          req.emit('error', reply);
          return;
        }
        const res = Object.assign(new EventEmitter(), {statusCode: reply[0]});
        onResponse(res);
        res.emit('data', reply[1]);
        res.emit('end');
      });
    };
    return req;
  });
  return server;
}

describe('FetchClient', () => {
  function createClient(ips: Record<string, string>, httpRequest = 1000): {client: FetchClient, storage: AsyncLocalStorage<Map<string, any>>} {
    const config = {
      getIps: () => ips,
      getClientPort: () => 5000,
      getDelays: () => ({httpRequest}),
    } as unknown as ConfigService;
    const semaphor = {getCurrentOperationId: () => 'test'} as unknown as SemaphorService;
    const storage = new AsyncLocalStorage<Map<string, any>>();
    return {client: new FetchClient(new Logger(), config, new Agent(), semaphor, storage), storage};
  }

  function inCombination<T>(storage: AsyncLocalStorage<Map<string, any>>, fn: () => Promise<T>, controller = new AbortController()): Promise<T> {
    return storage.run(new Map<string, any>([[ABORT_CONTROLLER, controller], [COMB_KEY, 'test']]), fn);
  }

  it('should report unknown destination instead of crashing while formatting the error', async() => {
    const {client, storage} = createClient({this: '127.0.0.1'});
    await expect(inCombination(storage, () => client.get('nope', '/app/ping')))
      .rejects.toThrow('unknown host nope');
  });

  it('should reject invalid port in ips instead of falling back to 443', async() => {
    const {client, storage} = createClient({this: '127.0.0.1:abc'});
    await expect(inCombination(storage, () => client.get('this', '/app/ping')))
      .rejects.toThrow('Invalid port in ips.this="127.0.0.1:abc"');
  });

  describe('requests', () => {
    it('sends to the host and clientPort from config, a port in ips wins', async() => {
      const server = fakeServer();
      const {client, storage} = createClient({a: '10.0.0.1', b: '10.0.0.2:5001'});
      await inCombination(storage, async() => {
        await client.get('a', '/app/ping');
        await client.get('b', '/app/ping');
      });
      expect(server.sent.map(s => [s.options.host, s.options.port, s.options.path, s.options.method])).toEqual([
        ['10.0.0.1', 5000, '/app/ping', 'GET'],
        ['10.0.0.2', 5001, '/app/ping', 'GET'],
      ]);
    });

    it('sends the payload as JSON with content headers, the run id as x-request-id, and query in the url', async() => {
      const server = fakeServer();
      const {client, storage} = createClient({a: '10.0.0.1'});
      await inCombination(storage, async() => {
        await client.post('a', '/keyboard/press', {payload: {keys: ['a']}});
        await client.get('a', '/process', {query: {name: 'game.exe'}});
      });
      expect(server.sent[0].body).toBe('{"keys":["a"]}');
      expect(server.sent[0].options.headers).toEqual({
        'x-request-id': 'test',
        'Content-Type': 'application/json',
        'Content-Length': 14,
      });
      expect(server.sent[1].options.path).toBe('/process?name=game.exe');
      expect(server.sent[1].options.headers).toEqual({'x-request-id': 'test'});
    });

    it('parses a JSON response, an empty or 204 response gives null', async() => {
      const server = fakeServer();
      const {client, storage} = createClient({a: '10.0.0.1'});
      await inCombination(storage, async() => {
        server.reply = [200, '{"pid": 7}'];
        expect(await client.get('a', '/x')).toEqual({pid: 7});
        server.reply = [200, ''];
        expect(await client.get('a', '/x')).toBeNull();
        server.reply = [204, 'ignored'];
        expect(await client.get('a', '/x')).toBeNull();
      });
    });

    it('fails on a response that is not JSON', async() => {
      const server = fakeServer();
      server.reply = [200, 'not json'];
      const {client, storage} = createClient({a: '10.0.0.1'});
      await expect(inCombination(storage, async() => client.get('a', '/x'))).rejects.toThrow(/Failed to parse not json/u);
    });

    it('an http error status fails with method, destination, status, url, payload and response body', async() => {
      const server = fakeServer();
      server.reply = [404, 'window not found'];
      const {client, storage} = createClient({a: '10.0.0.1'});
      await expect(inCombination(storage, async() => client.post('a', '/window', {payload: {wid: 1}})))
        .rejects.toThrow(/^POST:a:404 https:\/\/10\.0\.0\.1:5000\/window .*\{"wid":1\}.*window not found/u);
    });

    it('a connection error fails with FAIL as status', async() => {
      const server = fakeServer();
      server.reply = Error('connect ECONNREFUSED');
      const {client, storage} = createClient({a: '10.0.0.1:5001'});
      await expect(inCombination(storage, async() => client.get('a', '/app/ping')))
        .rejects.toThrow(/^GET:a:FAIL https:\/\/10\.0\.0\.1:5001\/app\/ping connect ECONNREFUSED/u);
    });

    it('times out after delays.httpRequest, a timeout given to the request wins, the http request is aborted', async() => {
      const server = fakeServer();
      server.reply = 'hang';
      const {client, storage} = createClient({a: '10.0.0.1'}, 30);
      await expect(inCombination(storage, async() => client.get('a', '/x'))).rejects.toThrow(/Request timed out after 30ms/u);
      await expect(inCombination(storage, async() => client.get('a', '/x', {timeout: 10}))).rejects.toThrow(/Request timed out after 10ms/u);
      expect(server.sent.every(s => (s.options.signal as AbortSignal).aborted)).toBe(true);
    });

    it('stopping the combination fails the request right away with the stop reason and aborts it', async() => {
      const server = fakeServer();
      server.reply = 'hang';
      const {client, storage} = createClient({a: '10.0.0.1'}, 10_000);
      const controller = new AbortController();
      const req = inCombination(storage, async() => client.get('a', '/x'), controller);
      setTimeout(() => controller.abort('Aborted by user'), 5);
      const started = Date.now();
      await expect(req).rejects.toThrow(/Aborted by user/u);
      expect(Date.now() - started).toBeLessThan(1000);
      expect((server.sent[0].options.signal as AbortSignal).aborted).toBe(true);
    });

    it('does not leave abort listeners or timers behind, on success and on failure', async() => {
      const server = fakeServer();
      const {client, storage} = createClient({a: '10.0.0.1'}, 60_000);
      const controller = new AbortController();
      await inCombination(storage, async() => {
        server.reply = [200, '{"ok": 1}'];
        await client.get('a', '/x');
        server.reply = [500, 'boom'];
        await expect(client.get('a', '/x')).rejects.toThrow(/boom/u);
      }, controller);
      // a long-running combination does many requests on one controller: listeners must not pile up
      expect(getEventListeners(controller.signal, 'abort')).toHaveLength(0);
      // the 60s timeout timers are cleared, otherwise jest reports open handles
    });
  });
});
