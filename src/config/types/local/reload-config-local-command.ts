import {z} from 'zod';
import {variableValueSchema} from '@/config/types/variables';

const reloadConfigLocalCommandSchema = z.object({
  reloadConfig: z.union([variableValueSchema, z.string()])
    .describe('Path to a new config. Leave it empty to reload the current one'),
}).strict().describe('Reloads current config or loads config from a new place');

type ReloadConfigLocalCommand = z.infer<typeof reloadConfigLocalCommandSchema>;

export {reloadConfigLocalCommandSchema};

export type {ReloadConfigLocalCommand};
