import 'package:flutter/material.dart';

import '../api_client.dart';
import '../version.dart';

class DashboardPage extends StatefulWidget {
  final Future<List<WorkflowSummary>> Function()? loadWorkflows;
  final Future<void> Function(String id, bool enabled)? setWorkflowEnabled;
  final Future<List<WorkflowRun>> Function(String id)? loadWorkflowRuns;

  const DashboardPage({
    super.key,
    this.loadWorkflows,
    this.setWorkflowEnabled,
    this.loadWorkflowRuns,
  });

  @override
  State<DashboardPage> createState() => _DashboardPageState();
}

class _DashboardPageState extends State<DashboardPage> {
  List<WorkflowSummary> _workflows = [];
  bool _isLoading = true;
  String? _errorMessage;
  final Set<String> _updatingWorkflowIds = {};

  @override
  void initState() {
    super.initState();
    _loadWorkflows();
  }

  Future<void> _loadWorkflows() async {
    try {
      final load = widget.loadWorkflows ?? ApiClient.instance.listWorkflows;
      final workflows = await load();
      if (!mounted) return;
      setState(() {
        _workflows = workflows;
        _errorMessage = null;
        _isLoading = false;
      });
    } catch (error) {
      debugPrint('Could not load workflows: $error');
      if (!mounted) return;
      setState(() {
        _errorMessage = error.toString();
        _isLoading = false;
      });
    }
  }

  Future<void> _retryLoading() async {
    setState(() {
      _isLoading = true;
      _errorMessage = null;
    });
    await _loadWorkflows();
  }

  Future<void> _setWorkflowEnabled(
    WorkflowSummary workflow,
    bool enabled,
  ) async {
    setState(() => _updatingWorkflowIds.add(workflow.id));
    try {
      final update =
          widget.setWorkflowEnabled ?? ApiClient.instance.setWorkflowEnabled;
      await update(workflow.id, enabled);
      if (!mounted) return;
      setState(() {
        _workflows = _workflows
            .map(
              (item) => item.id == workflow.id
                  ? item.copyWith(enabled: enabled)
                  : item,
            )
            .toList(growable: false);
      });
    } catch (error) {
      debugPrint('Could not update workflow enabled state: $error');
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Could not update workflow: $error')),
      );
    } finally {
      if (mounted) {
        setState(() => _updatingWorkflowIds.remove(workflow.id));
      }
    }
  }

  void _openHistory(WorkflowSummary workflow) {
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (context) => WorkflowHistoryPage(
          workflow: workflow,
          loadWorkflowRuns: widget.loadWorkflowRuns,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('Workflows'),
        actions: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Center(child: Text('v$releaseTag')),
          ),
        ],
      ),
      body: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 720),
          child: _buildContent(),
        ),
      ),
    );
  }

  Widget _buildContent() {
    if (_isLoading) {
      return const Center(child: CircularProgressIndicator());
    }
    if (_errorMessage != null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(_errorMessage!, textAlign: TextAlign.center),
              const SizedBox(height: 12),
              TextButton(
                onPressed: _retryLoading,
                child: const Text('Try again'),
              ),
            ],
          ),
        ),
      );
    }
    if (_workflows.isEmpty) {
      return const Center(child: Text('No workflows yet.'));
    }

    return ListView.separated(
      padding: const EdgeInsets.all(16),
      itemCount: _workflows.length,
      separatorBuilder: (context, index) => const SizedBox(height: 8),
      itemBuilder: (context, index) {
        final workflow = _workflows[index];
        return Card(
          child: SwitchListTile(
            isThreeLine: true,
            title: Text(workflow.name),
            subtitle: Text(
              'Version ${workflow.version} · ${workflow.enabled ? 'Active' : 'Disabled'}\n'
              'Latest run: ${runStatusLabel(workflow.latestRunStatus)}',
            ),
            secondary: IconButton(
              tooltip: 'View history for ${workflow.name}',
              onPressed: () => _openHistory(workflow),
              icon: const Icon(Icons.history),
            ),
            value: workflow.enabled,
            onChanged: _updatingWorkflowIds.contains(workflow.id)
                ? null
                : (enabled) => _setWorkflowEnabled(workflow, enabled),
          ),
        );
      },
    );
  }
}

String runStatusLabel(String? status) {
  switch (status) {
    case 'succeeded':
      return 'Success';
    case 'failed':
      return 'Failed';
    case 'no_action':
      return 'No action';
    case 'running':
      return 'Running';
    case 'queued':
      return 'Queued';
    default:
      return 'No runs';
  }
}

class WorkflowHistoryPage extends StatefulWidget {
  final WorkflowSummary workflow;
  final Future<List<WorkflowRun>> Function(String id)? loadWorkflowRuns;

  const WorkflowHistoryPage({
    super.key,
    required this.workflow,
    this.loadWorkflowRuns,
  });

  @override
  State<WorkflowHistoryPage> createState() => _WorkflowHistoryPageState();
}

class _WorkflowHistoryPageState extends State<WorkflowHistoryPage> {
  late final Future<List<WorkflowRun>> _runs =
      (widget.loadWorkflowRuns ?? ApiClient.instance.listWorkflowRuns)(
    widget.workflow.id,
  );

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text('${widget.workflow.name} history')),
      body: FutureBuilder<List<WorkflowRun>>(
        future: _runs,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const Center(child: CircularProgressIndicator());
          }
          if (snapshot.hasError) {
            return Center(
              child: Padding(
                padding: const EdgeInsets.all(24),
                child: Text(
                  'Could not load run history: ${snapshot.error}',
                  textAlign: TextAlign.center,
                ),
              ),
            );
          }
          final runs = snapshot.data ?? const <WorkflowRun>[];
          if (runs.isEmpty) {
            return const Center(child: Text('No runs yet.'));
          }
          return ListView.separated(
            padding: const EdgeInsets.all(16),
            itemCount: runs.length,
            separatorBuilder: (context, index) => const SizedBox(height: 8),
            itemBuilder: (context, index) {
              final run = runs[index];
              final started = run.startedAt ?? run.createdAt;
              return Card(
                child: ListTile(
                  leading: Icon(_statusIcon(run.status)),
                  title: Text(runStatusLabel(run.status)),
                  subtitle: Text(
                    'Started ${_formatDate(started)}'
                    '${run.finishedAt == null ? '' : '\nFinished ${_formatDate(run.finishedAt!)}'}'
                    '${run.errorCode == null ? '' : '\n${run.errorCode}'}',
                  ),
                  isThreeLine: run.finishedAt != null || run.errorCode != null,
                ),
              );
            },
          );
        },
      ),
    );
  }

  IconData _statusIcon(String status) {
    switch (status) {
      case 'succeeded':
        return Icons.check_circle_outline;
      case 'failed':
        return Icons.error_outline;
      case 'no_action':
        return Icons.remove_circle_outline;
      default:
        return Icons.schedule;
    }
  }

  String _formatDate(DateTime value) {
    final local = value.toLocal();
    final date =
        '${local.year.toString().padLeft(4, '0')}-${local.month.toString().padLeft(2, '0')}-${local.day.toString().padLeft(2, '0')}';
    final time =
        '${local.hour.toString().padLeft(2, '0')}:${local.minute.toString().padLeft(2, '0')}';
    return '$date $time';
  }
}
