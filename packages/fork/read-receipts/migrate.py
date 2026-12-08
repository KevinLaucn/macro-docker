#!/usr/bin/env python3
"""Copy legacy receipt facts into official receipts, in restartable transactions."""
import argparse
import os
from pathlib import Path
import subprocess
import uuid


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--apply', action='store_true', help='Apply to the explicitly selected database')
    parser.add_argument('--batch-size', type=int, default=500)
    parser.add_argument('--after', type=uuid.UUID, default=uuid.UUID(int=0))
    args = parser.parse_args()
    if not args.apply or not os.environ.get('READ_RECEIPTS_DATABASE_URL'):
        parser.error('Use --apply and set READ_RECEIPTS_DATABASE_URL to the intended database')
    if not 1 <= args.batch_size <= 1000:
        parser.error('--batch-size must be between 1 and 1000')
    database_url = os.environ['READ_RECEIPTS_DATABASE_URL']
    sql = Path(__file__).parent / 'backend/db/migrate.sql'
    cursor = str(args.after)
    total = 0
    while True:
        result = subprocess.run(
            ['psql', '--dbname', database_url, '--no-psqlrc', '--quiet', '--tuples-only', '--no-align',
             '--set=ON_ERROR_STOP=1', f'--set=cursor={cursor}',
             f'--set=batch_size={args.batch_size}', '--file', str(sql)],
            check=False, capture_output=True, text=True,
        )
        if result.returncode:
            # Never print the connection string or a constraint's token details.
            raise SystemExit(f'Backfill stopped at cursor {cursor} (psql exit {result.returncode}); verify the target connection and schema before retrying.')
        next_cursor, scanned, migrated = result.stdout.strip().split('|')
        total += int(migrated)
        if int(scanned) == 0:
            break
        cursor = str(uuid.UUID(next_cursor))
        print(f'cursor={cursor} scanned={scanned} migrated={migrated}', flush=True)
    print(f'Complete: {total} receipts merged. Re-running preserves existing tokens and counts.')


if __name__ == '__main__':
    main()
