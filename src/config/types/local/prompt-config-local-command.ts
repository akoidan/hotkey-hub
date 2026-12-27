import {z} from 'zod';
import {variableValueSchema} from '@/config/types/variables';

const promptConfigLocalCommandSchema = z.object({
  promptConfig: z.union([variableValueSchema, z.string()])
    .describe('Message displayed in the prompt. Leave it empty to use the default one'),
}).strict()
  .describe('Prompts the user in the CLI of this app to select one of previously loaded configs (configPath variable) and loads it');

type PromptConfigLocalCommand = z.infer<typeof promptConfigLocalCommandSchema>;

export {promptConfigLocalCommandSchema};

export type {PromptConfigLocalCommand};
