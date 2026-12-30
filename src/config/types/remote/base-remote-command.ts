import {z} from 'zod';
import {type VariableValue, variableValueSchema} from '@/config/types/variables';
import {schemaRootCache} from '@/config/types/cache';

const baseDestinationSchema = z.object({
  destination: z.union([variableValueSchema, z.string()]).superRefine((destination, ctx) => {
    const ipsKeys = new Set(Object.keys(schemaRootCache.data.ips ?? {}));

    if (!(destination as VariableValue).$ref && !schemaRootCache.data.ips[destination as string] ) {
      const allOptions = JSON.stringify(Array.from(ipsKeys));
      ctx.addIssue({
        code: 'custom',
        path: ['destination'],
        message: `"${JSON.stringify(destination)}" is not a valid destination, possible options are ${allOptions}`,
      });
    }
  }).describe('Remote PC from ips or aliases section to send this command to'),
}).strict();

const baseRemoteCommandSchema = baseDestinationSchema.extend({
  performOnRemote: z.string(),
}).strict();


type BaseRemoteCommand = z.infer<typeof baseRemoteCommandSchema>

export type {
  BaseRemoteCommand,
};

export {
  baseRemoteCommandSchema,
  baseDestinationSchema,

};