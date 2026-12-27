/* eslint-disable max-lines */
import {Inject, Injectable, Logger} from '@nestjs/common';
import {Agent, request} from 'https';
import {ConfigService} from '@/config/config-service';
import clc from 'cli-color';
import {SemaphorService} from '@/semaphor/semaphor-service';
import {ABORT_CONTROLLER, ASYNC_PROVIDER, COMB_KEY} from '@/asyncstore/async-storage-const';
import {AsyncLocalStorage} from 'async_hooks';
import {CustomError, RequestOptions} from '@/client/client-model';


@Injectable()
export class FetchClient {
  constructor(
    private readonly logger: Logger,
    private readonly config: ConfigService,
    private readonly agent: Agent,
    private readonly semaphorService: SemaphorService,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
  ) {
  }

  // eslint-disable-next-line max-lines-per-function
  private async executeRequest(
    method: 'GET' | 'POST' | 'PUT' | 'DELETE' | 'PATCH',
    client: string,
    url: string,
    payloadstr: string | null,
    controller: AbortController
  ): Promise<[string, number]> {
    const ips = this.config.getIps();
    let host = ips[client];
    if (!host) {
      throw Error(`Can't execute ${url}, unknown host ${client}`);
    }
    let port: number;
    if (host.includes(':')) {
      const [hostPart, portPart] = host.split(':');
      host = hostPart;
      port = parseInt(portPart, 10);
      if (Number.isNaN(port)) {
        // otherwise node silently falls back to 443
        throw Error(`Invalid port in ips.${client}="${ips[client]}"`);
      }
    } else {
      port = this.config.getClientPort();
    }
    if (!host) {
      const error = Error();
      (error as CustomError).statusCode = 1;
      (error as CustomError).response = `Desination "${client}" doesn't exist. Available are ${JSON.stringify(ips)}`;
      throw error;
    }
    return new Promise<[string, number]>((resolve, reject) => {
      const headers = this.getHeaders(payloadstr);
      const req = request({
        agent: this.agent,
        port,
        host,
        signal: controller.signal,
        protocol: 'https:',
        path: url,
        method,
        headers,
      }, (res) => {
        let data = '';
        res.on('data', (chunk: string) => (data += chunk));
        res.on('end', () => {
          if (res.statusCode! < 400) {
            resolve([data, res.statusCode!]);
          } else {
            const error = Error();
            (error as CustomError).statusCode = res.statusCode;
            (error as CustomError).response = data;
            reject(error);
          }
        });
      });

      if (payloadstr) {
        req.write(payloadstr);
      }
      this.logger.debug(`Executing ${method} https://${host}:${port}${url} ${payloadstr ?? ''}`);
      req.on('error', (error: Error) => {
        if (error?.message?.includes('self-signed certificate in certificate chain')) {
          reject(Error('Sever MTLS certificate missmatch'));
        } else {
          reject(error);
        }
      });
      req.end();
    });
  }

  private getHeaders(payloadstr: string | null): Record<string, string | number> {
    let headers: Record<string, string | number> = {
      // eslint-disable-next-line @typescript-eslint/naming-convention
      'x-request-id': this.semaphorService.getCurrentOperationId(),
    };
    if (payloadstr) {
      headers = {
        ...headers,
        // eslint-disable-next-line @typescript-eslint/naming-convention
        'Content-Type': 'application/json',
        // eslint-disable-next-line @typescript-eslint/naming-convention
        'Content-Length': Buffer.byteLength(payloadstr),
      };
    }
    return headers;
  }

  // eslint-disable-next-line
  private async makeRequest<T>(
    method: 'GET' | 'POST' | 'PUT' | 'DELETE' | 'PATCH',
    client: string,
    url: string,
    options: RequestOptions = {},
  ): Promise<T> {
    const payloadstr: string | null = options.payload ? JSON.stringify(options.payload) : null;
    if (options.query) {
      url += `?${new URLSearchParams(options.query).toString()}`;
    }
    try {
      const httpController = new AbortController(); // otherwise it will fail all commands
      let timeout: NodeJS.Timeout | null = null;
      let reject: ((error: Error) => void) |null = null ;
      const controller = this.asyncLocalStorage.getStore()?.get(ABORT_CONTROLLER) as AbortController;
      const combKey  = this.asyncLocalStorage.getStore()!.get(COMB_KEY) as string;
      const eventListener = (): void =>  {
        // eslint-disable-next-line @typescript-eslint/restrict-template-expressions
        this.logger.debug(`Aborting request ${combKey}, and clearing timeout ${timeout}`);
        clearTimeout(timeout!);
        httpController.abort();
        reject!(Error(controller.signal.reason as string));
      };
      const realTimeout = options.timeout ?? this.config.getDelays().httpRequest;
      let raceResult: [string, number];
      try {
        raceResult = await Promise.race([
          this.executeRequest(method, client, url, payloadstr, httpController),
          new Promise<never>((_, innerReject) => {
            reject = innerReject;
            timeout = setTimeout(() => {
              this.logger.debug(`Request timed out after ${realTimeout}ms`);
              controller.signal.removeEventListener('abort', eventListener);
              httpController.abort();
              innerReject(Error(`Request timed out after ${realTimeout}ms`));
            }, realTimeout);
            // eslint-disable-next-line
            this.logger.verbose(`Added timeout #${timeout} for ${realTimeout}ms`);
            controller.signal.addEventListener('abort', eventListener);
          }),
        ]);
      } finally {
        // also on failure (http error, connection refused, unknown host), otherwise timer and abort listener leak
        controller.signal.removeEventListener('abort', eventListener);
        clearTimeout(timeout!);
      }
      const [result, statusCode] = raceResult;

      this.logger.log(
        `${method}:${statusCode} ${clc.bold.green(client)} ${clc.yellow(url)} ` +
        `${payloadstr ?? ''} ${clc.xterm(7)('==>>')} ${result || 'void'}`
      );
      if ((statusCode as unknown as number) !== 204 && result) {
        try {
          return JSON.parse(result) as T;
        } catch (error: any) {
          throw new Error(`Failed to parse ${result}`);
        }
      }
      return null as T;
    } catch (error: unknown) {
      const status: number | 'FAIL' = (error as CustomError).statusCode ?? 'FAIL';
      // client can be unknown (e.g. destination from $ref), formatting the url must not hide the original error
      let hostname: string | undefined = this.config.getIps()[client];
      if (hostname === undefined) {
        hostname = `<unknown host ${client}>`;
      } else if (!hostname.includes(':')) {
        hostname = `${hostname}:${this.config.getClientPort()}`;
      }
      const fullUrl: string = `https://${hostname}${url}`;
      throw new Error(
        `${method}:${client}:${status} ${fullUrl} ${(error as Error).message}`
        + ` ${payloadstr ?? ''} ${clc.xterm(2)('==>>')} ${(error as CustomError).response ?? 'void'}`
      );
    }
  }

// eslint-disable-next-line @typescript-eslint/explicit-module-boundary-types
  async post<T>(client: string, url: string, options: RequestOptions = {}): Promise<T> {
    return this.makeRequest<T>('POST', client, url, options);
  }

  // eslint-disable-next-line @typescript-eslint/explicit-module-boundary-types
  async patch<T>(client: string, url: string, options: RequestOptions = {}): Promise<T> {
    return this.makeRequest<T>('PATCH', client, url, options);
  }

  // eslint-disable-next-line @typescript-eslint/explicit-module-boundary-types
  async put<T>(client: string, url: string, options: RequestOptions = {}): Promise<T> {
    return this.makeRequest<T>('PUT', client, url, options);
  }

  // eslint-disable-next-line @typescript-eslint/explicit-module-boundary-types
  async delete<T>(client: string, url: string, options: RequestOptions = {}): Promise<T> {
    return this.makeRequest<T>('DELETE', client, url, options);
  }

  async get<T>(client: string, url: string, options: RequestOptions = {}): Promise<T> {
    return this.makeRequest<T>('GET', client, url, options);
  }
}
