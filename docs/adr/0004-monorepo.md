# ADR-0004: Monorepo

- Status: Accepted (default; owner did not choose otherwise)
- Date: 2026-12-01

## Decision
Client, server build config, shared protocol, tools, docs and (later) backend live in one repository with one CI.

## Why
Protocol and gameplay data changes land atomically with the client/server that use them; one place for Claude to
read; one set of gates. Separate repos would need cross-repo version coordination the owner can't supervise.

## Consequences
CI must be path-aware (backend jobs only when `backend/` changes). Repo size grows with assets → Git LFS for
binary assets from M2.

## Reversal
Split by `git filter-repo` per top-level folder if ever needed.
