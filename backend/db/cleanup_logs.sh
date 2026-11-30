#!/bin/bash

# This script deletes log files older than 7 days from the PostgreSQL data directory.

find /var/lib/postgresql/data/log -name "*.log" -mtime +7 -delete