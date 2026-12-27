import {NestFactory} from '@nestjs/core';
import {AppModule} from '@/app/app.module';
import {ConsoleLogger} from '@/app/console-logger.service';
import * as process from 'node:process';
import {asyncLocalStorage} from '@/asyncstore/async-storage-value';
import {ABORT_CONTROLLER, COMB_KEY} from '@/asyncstore/async-storage-const';
import type {AppConfig, ReloadRequest} from '@/app/app-model';
import {isPortOpen, parseArgs, postLocalhost} from '@/app/utils';
import type {LogLevel} from '@nestjs/common';
import clc from 'cli-color';

asyncLocalStorage.run(
  new Map<string, any>()
    .set(COMB_KEY, 'init')
    .set(ABORT_CONTROLLER, new AbortController()),
    // eslint-disable-next-line max-lines-per-function
  () => {
    const logger = new ConsoleLogger(asyncLocalStorage);

    async function sendCommandToPort(args: AppConfig): Promise<void> {
      const body: ReloadRequest = {};
      if (args.configProvided) {
        body.configFile = args.configFile;
      }
      if (args.variablesProvided) {
        body.variablesFile = args.variablesFile;
      }
      if (Object.keys(body).length === 0) {
        throw new Error(`hotkey-hub is already running at port ${args.apiPort}`);
      }
      await postLocalhost(body, '/reload', args.apiPort);
      logger.log(`Applied new configuration ${JSON.stringify(body)} to already running hotkey-hub at port ${args.apiPort}`);
    }

    async function startApp(): Promise<void> {
      // eslint-disable-next-line
      const packageJson: string = require('../package.json').version;
      const args = await parseArgs(logger);
      logger.setLogLevel(args.logLevel as LogLevel);
      const portOpen = await isPortOpen(args.apiPort);
      if (args.apiServer && portOpen) {
        throw Error(`Hotkey is already running at port ${args.apiPort}`);
      }

      if (portOpen) {
        await sendCommandToPort(args);
      } else {
        logger.log(`Started hotkey-hub ${clc.bold.green(packageJson)} initilaziation`);
        const app = await NestFactory.create(AppModule.forRoot(args), {logger});
        try {
          await app.init(); // app Init creates http context and other trash
          // which we dont need. BUT it allows app.close() and shutdownhooks
          // createAppContext doesn't call onDestoy if startup fails.
          // thus leaves hanging resources like rgbsocket opened or hotkey shorcuts being listened
          if (args.apiServer) {
            logger.log(`Starting hotkey-hub daemon api at port ${args.apiPort}`);
            await app.listen(args.apiPort, '127.0.0.1');
          }
        } catch (e: any) {
          await app.close();
          throw e;
        }
      }
    }

    function procesError(err: unknown): void {
      function onKey(key: string): void {
        const lower = key.toLowerCase();
        if (lower.includes('r')) {
          process.stdin.removeListener('data', onKey);
          process.stdin.setRawMode(false);
          process.stdin.pause();
          startApp().catch(procesError);
        } else if (lower.includes('q') || key.includes('\u0003')) { // \u0003 = ctrl+c, raw mode doesn't emit SIGINT
          process.stdin.removeListener('data', onKey);
          process.exit(1);
        }
      }

      logger.fatal(err as (string | Error), (err as Error)?.stack);
      if (process.platform === 'win32') {
        process.stdin.setRawMode(true);
        process.stdin.resume();
        process.stdin.setEncoding('utf8');
        logger.log('Press R to reload or Q to exit...');
        // not .once(): any other key must keep listening, otherwise stdin stays in raw mode with no listener and app freezes
        process.stdin.on('data', onKey);
      } else {
        process.exit(1);
      }
    }

    startApp().catch(procesError);
  }
);
