#!/bin/sh

find /var/log/postgresql/ -name "*.log" -mtime +6 -delete -print