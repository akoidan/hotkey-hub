import {Inject, Injectable, Logger} from '@nestjs/common';
import {ConfigService} from '@/config/config-service';
import {VariableResolutionService} from '@/local/variable-resolution.service';
import {DelayService} from '@/local/delay.service';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {MacroLocalCommand} from '@/config/types/local/local-commands';
import {UnknownCommand} from '@/config/types/commands';
import {Delay} from '@/config/types/remote/base-remote-command';
import {SemaphorService} from '@/semaphor/semaphor-service';
import {Ajv} from 'ajv';
import type {JsonSchema, MacroDefinition} from '@/config/types/local/macro-local-command';
import {ASYNC_PROVIDER, VARIABLES} from '@/asyncstore/async-storage-const';
import {AsyncLocalStorage} from 'async_hooks';

@Injectable()
export class MacroLocalHandler extends BaseLocalHandler {
  private readonly ajvDefaults = new Ajv({strict: false, useDefaults: true});

  constructor(
    private readonly configService: ConfigService,
    private readonly variableService: VariableResolutionService,
    private readonly semaphoreService: SemaphorService,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
    private readonly delayService: DelayService,
    protected readonly logger: Logger,
  ) {
    super();
  }

  canHandle(command: UnknownCommand): command is MacroLocalCommand {
    return 'macro' in (command as MacroLocalCommand);
  }


  public applySchemaDefaults(val: unknown, schema: JsonSchema): unknown {
    const cloned = structuredClone(val);
    const res = this.ajvDefaults.compile(schema)(cloned);
    if (!res) {
      throw Error(`Unable to validate data ${JSON.stringify(cloned)} for schema ${JSON.stringify(schema)}`);
    }
    return cloned;
  }

  public getPreparedCommand(input: MacroLocalCommand, macroDefinition: MacroDefinition): MacroLocalCommand {
    const preparedCommand = this.variableService.replaceVariables(input);
    if (preparedCommand.variables) {
      preparedCommand.variables = this.applySchemaDefaults(preparedCommand.variables, {
        type: 'object',
        properties: macroDefinition.variables,
      }) as Record<string, any>;
      for (const req of (macroDefinition.requiredVariables ?? [])) {
        if (!(req in preparedCommand.variables)) {
          throw Error(`Required variable "${req}" not found. for macro ${input.macro}`);
        }
      }
    }
    return preparedCommand;
  }

  public async execute(
    input: MacroLocalCommand,
    combDelayAfter: number | undefined,
    combDelayBefore: number | undefined,
    tId: string | undefined | null,
  ): Promise<void> {
    const macroDefinition = this.configService.getMacros()[input.macro];
    if (!macroDefinition) {
      throw new Error(`Macro ${input.macro} not found.`);
    }
        await this.semaphoreService.spawnPromiseChild(
      `m=${input.macro}`,
      async() => {
        const preparedCommand = this.getPreparedCommand(input, macroDefinition);
        if (typeof preparedCommand.delayBefore === 'number') { // resolved by replaceVariables, skip if undefined
          // if it's a macro, delay in this macro won't be passed down
          // but would be await after any commands in this macro has run yet as expected, this is why on top we are not passing it
          await this.delayService.awaitDelay(preparedCommand.delayBefore as number, undefined, 'before', 'macro');
        }

        this.asyncLocalStorage.getStore()!.set(VARIABLES, {...preparedCommand.variables});

        for (let i = 0; i < macroDefinition.commands.length; i++) {
          await this.semaphoreService.spawnPromiseChild(
            `c=${String(i)}`,
            async() => {
              // resolved with macro variables, otherwise a {$ref} delay is passed down to nested commands as is
              const command = macroDefinition.commands[i] as Delay;
              const delayA = (this.variableService.getValue(command.delayAfter) as number | undefined) ?? combDelayAfter;
              const delayB = (this.variableService.getValue(command.delayBefore) as number | undefined) ?? combDelayBefore;
              await this.startChain.handle(macroDefinition.commands[i], delayA, delayB, tId);
            }
          );
        }
        // commands in this macro has been already ran in the loop
        // await delay before the next command after this macro runs
        if (typeof preparedCommand.delayAfter === 'number') { // resolved by replaceVariables, skip if undefined
          await this.delayService.awaitDelay(preparedCommand.delayAfter as number, undefined, 'after', 'macro'); // if it's a macro, delay in this macro won't be passed down
          // but would be await after all commands in this macro as expected, this is why on top we are not passing it
        }
      },
      '='
    );
  }
}
