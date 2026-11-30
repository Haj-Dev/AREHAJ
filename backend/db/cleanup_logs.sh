#!/bin/bash

# This script deletes log files older than 7 days from the PostgreSQL data directory.

find /var/log/postgresql/ -name "*.log" -mtime +7 -delete