import {Logger} from '@nestjs/common';
import {Agent} from 'https';
import {AsyncLocalStorage} from 'async_hooks';
import {FetchClient} from '../src/client/http-client';
import {ABORT_CONTROLLER, COMB_KEY} from '../src/asyncstore/async-storage-const';
import type {ConfigService} from '../src/config/config-service';
import type {SemaphorService} from '../src/semaphor/semaphor-service';

describe('FetchClient', () => {
  function createClient(ips: Record<string, string>): {client: FetchClient, storage: AsyncLocalStorage<Map<string, any>>} {
    const config = {
      getIps: () => ips,
      getClientPort: () => 5000,
      getDelays: () => ({httpRequest: 1000}),
    } as unknown as ConfigService;
    const semaphor = {getCurrentOperationId: () => 'test'} as unknown as SemaphorService;
    const storage = new AsyncLocalStorage<Map<string, any>>();
    return {client: new FetchClient(new Logger(), config, new Agent(), semaphor, storage), storage};
  }

  function inCombination<T>(storage: AsyncLocalStorage<Map<string, any>>, fn: () => Promise<T>): Promise<T> {
    return storage.run(new Map<string, any>([[ABORT_CONTROLLER, new AbortController()], [COMB_KEY, 'test']]), fn);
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
});
