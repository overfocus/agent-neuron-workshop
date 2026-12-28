import assert from 'node:assert/strict';
import { test } from 'node:test';
import { total } from '../src/total.mjs';

test('a meal costs what its parts cost', () => assert.equal(total([{ cents: 1200 }, { cents: 850 }]), 2050));
