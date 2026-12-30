/* eslint-disable max-lines*/
import {ConfigData, configSchema, IpsData} from '@/config/types/root';
import {parse, type ParseError, printParseErrorCode} from 'jsonc-parser';
import {Inject, Injectable, Logger} from '@nestjs/common';
import {ZodError, ZodIssue, ZodSchema} from 'zod';
import {schemaRootCache} from '@/config/types/cache';
import {Variables, variablesSchema} from '@/config/types/variables';
import {Shortcut} from '@/config/types/shortcut';
import {ConfigProvider} from '@/config/interfaces';
import {ConfigReaderService} from '@/config/config-reader-service';
import clc from 'cli-color';
import {DelayData} from '@/config/types/delays';
import {ConfigCombination, SAVE_TIMEOUT} from '@/config/config-model';
import {MacroList} from '@/config/types/local/local-commands';
import {ENV, ZodErrorCollected} from '@/config/types/config-path';
import {basename} from 'path';
import {RgbData} from '@/config/types/rgb';
import {ASYNC_PROVIDER, VARIABLES} from '@/asyncstore/async-storage-const';
import {AsyncLocalStorage} from 'async_hooks';

@Injectable()
export class ConfigService implements ConfigProvider {
  private configData: ConfigData | null = null;

  private variables: Variables = {} as Variables;

  private variablesSaveTimeoutId: NodeJS.Timeout | null = null;

  // eslint-disable-next-line @typescript-eslint/max-params
  constructor(
    private readonly logger: Logger,
    @Inject(ENV)
    private readonly envVars: Record<string, string | undefined>,
    private readonly configReader: ConfigReaderService,
    @Inject(SAVE_TIMEOUT)
    private readonly saveTimeout: number,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
  ) {
    this.logger.verbose(`Created new instance of config service from ${configReader.getConfigPath()}`);
  }


  private collectAllErrors(
    issue: ZodError | ZodIssue | ZodIssue[],
    errors: ZodErrorCollected[],
    contextPath: (string | number)[] = []
  ): void {
    if (Array.isArray(issue)) {
      for (const subIssue of issue) {
        this.collectAllErrors(subIssue, errors, contextPath);
      }
      return;
    }
    if (issue instanceof ZodError) {
      for (const subIssue of issue.issues) {
        this.collectAllErrors(subIssue, errors, contextPath);
      }
      return;
    }
    const zodIssue = issue as ZodIssue;
    if (zodIssue.code === 'invalid_union') {
      const unionIssue = zodIssue as ZodIssue & { errors: ZodError[] };
      const unionContextPath = [...contextPath, ...(unionIssue.path as (string | number)[])];
      for (const unionError of unionIssue.errors) {
        this.collectAllErrors(unionError, errors, unionContextPath);
      }
      return;
    }
    this.extractIssue(zodIssue, errors, contextPath);
  }

  private extractIssue(zodIssue: ZodIssue, errors: ZodErrorCollected[], contextPath: (string | number)[] = []): void {
    const fullPath = [...contextPath, ...zodIssue.path];
    if (zodIssue.message && zodIssue.message !== 'Invalid input') {
      const errorObj: ZodErrorCollected = {
        path: fullPath.join('.'),
        message: zodIssue.message,
      };
      if (zodIssue.code === 'invalid_type') {
        const typeIssue = zodIssue as ZodIssue & { expected?: string[], received?: string };
        if (typeIssue.expected) {
          errorObj.expected = typeIssue.expected;
        }
        if (typeIssue.received) {
          errorObj.received = typeIssue.received;
        }
      }
      errors.push(errorObj);
    }
  }

  private formatZodError(error: ZodError): string {
    const errors: ZodErrorCollected[] = [];
    this.collectAllErrors(error, errors);

    if (errors.length > 0) {
      // Format the first error in detail
      const [firstError] = errors;
      const location = firstError.path ? ` at ${firstError.path}` : '';
      let errorMessage = `${firstError.message}${location}`;

      if (firstError.expected && firstError.received) {
        /* eslint-disable-next-line @typescript-eslint/restrict-template-expressions */
        errorMessage += ` (expected ${firstError.expected}, received ${firstError.received})`;
      }

      if (errors.length > 1) {
        const otherErrors = errors.slice(1, 4);
        const more = errors.length - 1 > otherErrors.length ? ` and ${errors.length - 1 - otherErrors.length} more` : '';
        const moreString = more ? `\n... ${more} errors not shown` : '';
        const otherErrorMessages = otherErrors.map(e => e.path ? `- ${e.path}: ${e.message}` : `- ${e.message}`).join('\n');
        errorMessage += `\nOther issues:\n${otherErrorMessages}${moreString}`;
      }

      return errorMessage;
    }

    // If we couldn't find specific errors, show a more helpful message
    return 'Validation failed. Please check your configuration. ' +
      'This might be due to a required field missing or an invalid value type.';
  }

  private async validateWithErrorHandling<T>(schema: ZodSchema, data: any, context: string): Promise<T> {
    try {
      return await schema.parseAsync(data) as T;
    } catch (error: any) {
      if (error instanceof ZodError) {
        throw new Error(`[${context}] ${this.formatZodError(error)}`, {
          cause: error,
        });
      }
      throw error;
    }
  }

  // jsonc-parser never throws: without checking errors, a cut-off file loads as a partial config
  private parseJsonc(text: string, context: string): unknown {
    const errors: ParseError[] = [];
    const result: unknown = parse(text, errors, {allowTrailingComma: true});
    if (errors.length > 0) {
      const [{error, offset}] = errors;
      const before = text.slice(0, offset).split('\n');
      const position = `line ${before.length}, column ${before[before.length - 1].length + 1}`;
      throw new Error(`[${context}] Invalid JSON: ${printParseErrorCode(error)} at ${position}`);
    }
    return result;
  }

  public async validateVariableConf(): Promise<Variables> {
    this.logger.debug('Validating variables config');
    const variablesConfigString = await this.configReader.loadVariablesConfigString();
    const variables = variablesConfigString ? this.parseJsonc(variablesConfigString, 'Variables Config') as Variables : {};
    // delays always come from the config, the saved ones are ignored. Dropped before validation,
    // so a file saved by an older version (with global delays) still loads
    delete (variables as Partial<Variables>).delays;
    return this.validateWithErrorHandling(variablesSchema, variables, 'Variables Config');
  }

  public printShortcuts(): void {
    const combinations = (this.configData!.combinations as Shortcut[])
      .map((combination): ConfigCombination => ({
        shortCut: combination.shortCut,
        name: combination.name,
      }))
      .sort((a, b) => a.shortCut.localeCompare(b.shortCut));

    combinations.forEach((combination) => {
      this.logger.log(`${clc.green.bold(combination.shortCut)}: ${combination.name}`);
    });
  }

  public async loadConfig(): Promise<void> {
    if (this.configData) {
      throw new Error('Config already loaded');
    }
    await this.parseConfig();
    this.printShortcuts();
  }

  public async parseConfig(): Promise<void> {
    this.logger.debug('parsing config');
    let variables = await this.validateVariableConf();
    this.logger.debug('Validating global config');
    const configString = await this.configReader.loadConfigString();
    const parsedNoDefault = this.parseJsonc(configString, 'main confg') as ConfigData;
    schemaRootCache.data = parsedNoDefault;
    const configData = await this.validateWithErrorHandling<ConfigData>(configSchema, parsedNoDefault, 'main confg');
    schemaRootCache.data = null!;
    this.configData = configData;
    if (this.configData.variables) {
      // delays always come from the config (defaults if it has none), never from the variables file:
      // they live in variables only so expressions can change them at run time
      variables = {...variables, ...this.configData.variables};
    }
    this.variables = variables;
    if (!variables.configPath) {
      variables.configPath = [];
    }
    const configPath = this.configReader.getConfigPath();
    if (Array.isArray(variables.configPath) && !variables.configPath.includes(configPath)) {
      variables.configPath.push(configPath);
    }
    this.setVariable('configPath', variables.configPath);
    if (this.configData.name) {
      this.logger.log(`Loaded config ${clc.bold.green(this.configData.name)} from ${configPath}`);
    } else {
      this.logger.log(`Loaded config from ${configPath}`);
    }
  }

  public getName(): string {
    return this.configData!.name ?? basename(this.configReader.getConfigPath());
  }

  public getIps(): IpsData {
    return this.configData!.ips;
  }

  public getOpenRgb(): RgbData {
    return this.configData!.rgb;
  }

  public getCombinations(): Shortcut[] {
    return this.configData!.combinations;
  }

  public getMacros(): NonNullable<MacroList> {
    return this.configData!.macros ?? {};
  }

  public getVariables(): NonNullable<Variables> {
    return this.variables;
  }

  public getDelays(): NonNullable<DelayData> {
    // eslint-disable-next-line @typescript-eslint/no-unsafe-return
    return this.variables?.delays ?? ({} as NonNullable<DelayData>);
  }

  public getClientPort(): number {
    return this.configData!.clientPort!;
  }

  public setVaribleToContext(name: string, value: unknown): void {
    if (this.asyncLocalStorage.getStore()?.get(VARIABLES)) {
      (this.asyncLocalStorage.getStore()?.get(VARIABLES) as Record<string, any>)[name] = value;
    }
  }

  public setVariable(name: string, value: unknown, printLog: boolean = false): void {
    if (typeof name !== 'string') {
      throw new Error(`Unable to assign variable ${JSON.stringify(name)} to value ${JSON.stringify(value)}, cause key is not a string`);
    }
    this.setVaribleToContext(name, value);
    // save to global variables
    this.variables[name] = value;
    if (printLog) {
      this.logger.log(`${clc.bold.green(name)}=${clc.yellow(JSON.stringify(value))}`);
    } else {
      this.logger.debug(`Settings variable ${name}=${JSON.stringify(value)}`);
    }
    if (this.saveTimeout < 0) {
      return; // do not perform save on tests
    }
    if (this.variablesSaveTimeoutId) {
      clearTimeout(this.variablesSaveTimeoutId);
    }
    // prevent multiple saves during sync actions
    // eslint-disable-next-line @typescript-eslint/no-misused-promises
    const timeoutId = setTimeout(async(): Promise<void> => {
      this.variablesSaveTimeoutId = null;
      try {
        await this.configReader.saveVariablesConfigString(this.variables);
      } catch(e: any) {
        this.logger.error(`Unable to save variables because ${e?.message || e}`, e.stack);
      }
    }, this.saveTimeout); // I hope save to disk a file takes less than 1s,
    // so we dont save while other process is saving
    // also prevents multiple async spam for variables backup
    // we can sacrifice 1s of old variable
    // eslint-disable-next-line
    this.logger.verbose(`Added timeout #${timeoutId} for ${this.saveTimeout}ms`);
    this.variablesSaveTimeoutId = timeoutId;
  }

  public getGlobalVars(): Record<string, string | undefined> {
    return this.envVars;
  }
}
